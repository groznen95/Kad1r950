#!/usr/bin/env python3
"""Самолёты и погода аэропортов на рации, звук с рации на Mac. Ставить ничего не нужно:

    python3 mac_radio.py            найти кабель, открыть страницу в браузере
    python3 mac_radio.py --quiet    не открывать страницу (для автозагрузки): она на http://127.0.0.1:7312/
    python3 mac_radio.py ПОРТ       свой порт (/dev/cu...) или tcp:HOST:PORT симулятора
    python3 mac_radio.py --selftest

Связь по кабелю или, без звука, по Bluetooth: его держит сама страница, поэтому нужен Chrome или Edge.
Самолёты: adsb.lol (данные ODbL), запасной источник adsb.fi. Им уходит только место с точностью до 0,1 градуса.
Погода: сводки METAR с aviationweather.gov.
"""
import collections, fcntl, glob, json, math, os, re, select, socket, struct, sys, termios, threading, time, tty
import urllib.request, webbrowser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HELLO, BAUD, PHONE_POS, AUDIO, AUDIO_DATA, PLANES, WEATHER = 0x01, 0x20, 0x37, 0x56, 0x57, 0x6F, 0x6E  # ferrite_core::link::msg
FAST = 230_400  # 115200 is too slow for the audio
ON_MAP = 16  # of the radio's 20 places: the rest stay for aircraft heard on ACARS
SOURCES = ("https://api.adsb.lol/v2/point/{:.1f}/{:.1f}/150", "https://opendata.adsb.fi/api/v2/lat/{:.1f}/lon/{:.1f}/dist/150")
METAR = "https://aviationweather.gov/api/data/metar?format=raw&ids="
AIRPORTS = {"UUWW": ("Внуково", 55.59, 37.26), "UUEE": ("Шереметьево", 55.97, 37.41), "UUDD": ("Домодедово", 55.41, 37.91),
            "UUBW": ("Жуковский", 55.55, 38.15), "URMG": ("Грозный", 43.39, 45.70)}  # the radio keeps 5
MOSCOW = 3 * 3600
WEB = 7312
HERE = 90  # s since the page last asked: a browser lets a hidden page ask once a minute
AGAIN = 600  # s: an aircraft away this long is told of again


def crc16(data):
    crc = 0xFFFF
    for b in data:
        crc ^= b << 8
        for _ in range(8):
            crc = ((crc << 1) ^ 0x1021 if crc & 0x8000 else crc << 1) & 0xFFFF
    return crc


def cobs(src):
    out, run = bytearray(), bytearray()
    for b in src + b"\0":
        if b:
            run.append(b)
        if not b or len(run) == 254:
            out += bytes([len(run) + 1]) + run
            run.clear()
    return bytes(out)


def uncobs(src):
    out, i = bytearray(), 0
    while i < len(src):
        n = src[i]
        if i + n > len(src):
            raise ValueError("cobs")
        out += src[i + 1:i + n]
        i += n
        if n < 255 and i < len(src):
            out.append(0)
    return bytes(out)


def ulaw(u):
    u = ~u & 255
    t = (((u & 15) << 3) + 0x84) << (u >> 4 & 7)
    return 0x84 - t if u & 0x80 else t - 0x84


PCM = [struct.pack("<h", ulaw(u)) for u in range(256)]


def name8(s):
    return "".join(c for c in str(s or "") if "!" <= c <= "~")[:8]


def distance(lat, lon, la, lo):
    return math.hypot(la - lat, (lo - lon) * math.cos(math.radians(lat))) * 111.2


def nearest(answer, lat, lon):
    """The aircraft in the air around a place, the nearest first, from a source's answer; anything malformed is left out."""
    out = []
    for a in answer.get("ac") or answer.get("aircraft") or []:
        try:
            la, lo, alt = float(a["lat"]), float(a["lon"]), a.get("alt_baro")
            reg = name8(a.get("r")) or name8(a.get("hex"))
            if alt == "ground" or not reg or abs(la) > 90 or abs(lo) > 180 or float(a.get("seen_pos") or 0) > 60:
                continue
            km = distance(lat, lon, la, lo)
            out.append({"flight": name8(a.get("flight")), "reg": reg, "lat": la, "lon": lo, "km": round(km),
                        "alt": max(-300, min(30000, round(float(alt or 0) * 0.3048))),
                        "kmh": max(0, min(9999, round(float(a.get("gs") or 0) * 1.852)))})
        except (KeyError, TypeError, ValueError, OverflowError):
            continue
    return sorted(out, key=lambda p: p["km"])


# a ticket's airline code: the one its aircraft gives
CODES = {"SU": "AFL", "S7": "SBI", "U6": "SVR", "DP": "PBD", "UT": "UTA", "N4": "NWS", "FV": "SDM", "5N": "AUL", "WZ": "RWZ", "A4": "AZO"}


def bare(s):
    """A flight or a registration to compare: SU 0123 is AFL123, ra73758 is RA-73758."""
    s = re.sub("[^A-Z0-9]", "", s.upper())
    if s[:2] in CODES and s[2:].isdigit():
        s = CODES[s[:2]] + s[2:]
    return re.sub("^([A-Z]{3})0+(?=.)", r"\1", s)


def is_flight(p, want):
    return bool(want) and bare(want) in (bare(p["flight"]), bare(p["reg"]))


def worth(planes, radius, flight, told, now):
    """The aircraft to tell of now, one at a time: the flight waited for, else one inside the radius; `told` keeps when
    each was last there."""
    found = None
    for p in sorted(planes, key=lambda p: not is_flight(p, flight)):
        if is_flight(p, flight) or p["km"] < radius:
            if now - told.get(p["reg"], -AGAIN) >= AGAIN:
                if found:
                    continue  # its turn is next time
                found = p
            told[p["reg"]] = now
    return found


SKY = {"FEW": "малооблачно", "SCT": "рассеянные облака", "BKN": "облачно", "OVC": "сплошная облачность", "VV": "неба не видно, видимость вверх"}
WHAT = {"TS": "гроза", "SH": "ливень", "FZ": "переохлажденный", "BL": "метель", "DR": "поземок", "RA": "дождь", "SN": "снег", "DZ": "морось",
        "GR": "град", "GS": "крупа", "PL": "ледяной дождь", "SG": "снежные зерна", "FG": "туман", "BR": "дымка", "HZ": "мгла",
        "FU": "дым", "DU": "пыль", "SA": "песок", "SQ": "шквал", "IC": "ледяные иглы", "UP": "осадки"}
WX = re.compile(r"([-+]|VC)?((?:MI|BC|PR|DR|BL|SH|TS|FZ|%s)+)$" % "|".join(k for k in WHAT if k not in ("TS", "SH", "FZ", "BL", "DR")))


def metar(raw, now):
    """A METAR's airport and its text in Russian, a line each; None: not one of ours, malformed, or over 3 hours old."""
    m = re.match(r"(?:METAR |SPECI )?(?:COR )?([A-Z]{4}) (\d\d)(\d\d)(\d\d)Z (.*)", raw)
    if not m or m[1] not in AIRPORTS:
        return None
    day, at = now - now % 86400, int(m[3]) * 3600 + int(m[4]) * 60
    seen = next((d + at for d in (day, day - 86400) if time.gmtime(d).tm_mday == int(m[2]) and -600 < now - d - at < 3 * 3600), None)
    if seen is None:
        return None
    out, wx, sky = ["%s %s" % (AIRPORTS[m[1]][0], time.strftime("%d.%m %H:%M", time.gmtime(seen + MOSCOW)))], [], []
    see = temp = None
    for w in m[5].split():
        if w in ("RMK", "NOSIG", "BECMG", "TEMPO", "="):
            break
        if g := re.match(r"(\d{3}|VRB)(\d\d)(?:G(\d\d))?(MPS|KT)$", w):
            ms = lambda v: round(int(v) * (0.514 if g[4] == "KT" else 1))
            wind = "Штиль" if g[2] == "00" else "Ветер %s, %d м/с" % ("переменный" if g[1] == "VRB" else "%d гр." % int(g[1]), ms(g[2]))
            out.append(wind + (", порывы %d" % ms(g[3]) if g[3] else ""))
        elif w == "CAVOK":
            see = "больше 10 км, ясно"
        elif see is None and re.match(r"\d{4}(NDV)?$", w):
            v = int(w[:4])
            see = "больше 10 км" if v == 9999 else "%d м" % v if v < 1000 else ("%.1f км" % (v / 1000)).replace(".0", "").replace(".", ",")
        elif g := re.match(r"(FEW|SCT|BKN|OVC|VV)(\d{3})(CB|TCU)?", w):
            sky.append("%s %d м%s" % (SKY[g[1]], round(int(g[2]) * 30.48, -1), ", грозовые" if g[3] == "CB" else ""))
        elif g := re.match(r"(M?)(\d\d)/(M?\d\d)?$", w):
            temp = "Температура %s%d" % ("-" if g[1] and int(g[2]) else "+" if int(g[2]) else "", int(g[2]))
        elif g := re.match(r"Q(\d{4})$", w):
            out.append("Давление %d гПа, %d мм" % (int(g[1]), round(int(g[1]) * 0.75006)))
        elif g := WX.match(w):
            parts = [WHAT[k] for k in re.findall("..", g[2]) if k in WHAT]
            wx.append(({"-": "слабый ", "+": "сильный ", "VC": "рядом "}.get(g[1], "") if len(parts) else "") + ", ".join(parts))
    if see:
        out.insert(2, "Видимость " + see)
    if temp:
        out.append(temp)
    if wx:
        out.append("Явления: " + ", ".join(wx))
    if sky:
        out.append("Небо: " + ", ".join(sky[:2]))
    return m[1], "\n".join(out)


def record(p):
    return struct.pack("<8s8siihH", p["flight"].encode(), p["reg"].encode(), round(p["lat"] * 1e7), round(p["lon"] * 1e7),
                       p["alt"] // 10, p["kmh"])


class Port:
    slow = False

    def __init__(self, spec):
        self.sock = None
        if spec.startswith("tcp:"):
            _, host, port = spec.split(":")
            self.sock = socket.create_connection((host, int(port)), timeout=3)
            self.fd = self.sock.fileno()
        else:
            self.fd = os.open(spec, os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
            fcntl.ioctl(self.fd, termios.TIOCEXCL)  # Console can't open it meanwhile, rather than both reading it
            tty.setraw(self.fd)
            self.baud(115_200)

    def baud(self, rate):
        if not self.sock:
            t = termios.tcgetattr(self.fd)
            t[2] |= termios.CLOCAL | termios.CREAD
            t[4] = t[5] = getattr(termios, "B%d" % rate)
            termios.tcsetattr(self.fd, termios.TCSADRAIN, t)

    def write(self, b):
        while b:
            if not select.select([], [self.fd], [], 2)[1]:
                raise OSError("рация не принимает данные")
            b = b[os.write(self.fd, b):]

    def read(self, wait):
        if not select.select([self.fd], [], [], wait)[0]:
            return b""
        b = os.read(self.fd, 4096)
        if not b:
            raise OSError("кабель отключён")
        return b

    def close(self):
        self.sock.close() if self.sock else os.close(self.fd)


class BlePort:
    """Bluetooth: the page holds it, and carries the bytes to (`out`) and from (`put`) here."""
    sock, slow = True, True  # no port speed to change

    def __init__(self):
        self.out, self.got, self.come, self.open = collections.deque(), bytearray(), threading.Condition(), True

    def write(self, b):
        self.out.extend(b[i:i + 20] for i in range(0, len(b), 20))

    def put(self, b):
        with self.come:
            self.got += b
            self.come.notify()

    def read(self, wait):
        with self.come:
            if not self.got and self.open:
                self.come.wait(wait)
            if not self.open:
                raise OSError("Bluetooth отключился")
            b = bytes(self.got)
            self.got.clear()
            return b

    def close(self):
        self.open = False


class Radio(threading.Thread):
    """The only thread that touches the cable; the web page's threads read and set its plain fields."""

    def __init__(self, spec):
        super().__init__(daemon=True)
        self.spec, self.port, self.buf, self.seq = spec, None, bytearray(), 0
        self.state, self.note, self.planes, self.where = "Ищу кабель", "", [], None
        self.fresh = threading.Event()  # new aircraft to send
        self.show = False
        self.source, self.metars = "", {}
        self.listeners = []  # a deque of PCM pieces for each page listening
        self.ble = None  # the page's Bluetooth
        self.seen = -HERE  # when the page last asked: without it the cable is left to others
        self.opened, self.changed = threading.Event(), threading.Event()  # the page is there; it asks for other aircraft
        self.on = False
        self.radius, self.flight, self.near = 0, "", None  # to tell of; the aircraft to tell of now
        self.weather, self.show_weather, self.new_weather = [], False, threading.Event()

    def ask(self, ty, payload=b"", wait=None):
        """One request; its status and the rest of the answer."""
        self.seq = self.seq + 1 & 255
        body = bytes([ty, self.seq]) + payload
        self.port.write(b"\0" + cobs(body + struct.pack("<H", crc16(body))) + b"\0")
        until = time.monotonic() + (wait or (6 if self.port.slow else 1.5))
        while time.monotonic() < until:
            for f in self.frames(0.05):
                if f[0] == ty | 0x80 and f[1] == self.seq and len(f) > 2:
                    return f[2], f[3:]
        raise TimeoutError("рация не отвечает")

    def frames(self, wait):
        self.buf += self.port.read(wait)
        out = []
        while b"\0" in self.buf:
            raw, _, self.buf = self.buf.partition(b"\0")
            try:
                f = uncobs(raw)
            except ValueError:
                continue
            if len(f) < 4 or crc16(f[:-2]) != struct.unpack("<H", f[-2:])[0]:
                continue
            if f[0] == AUDIO_DATA:
                pcm = b"".join(PCM[c] for c in f[6:-2])
                for q in list(self.listeners):
                    q.append(pcm)
            else:
                out.append(f[:-2])
        return out

    def hello(self):
        st, rest = self.ask(HELLO, bytes([1, 0]) + bytes(7) + b"mac_radio")
        if st or rest[:1] != b"\x01":
            raise OSError("рация не приняла соединение (код %d)" % st)

    def connect(self, spec):
        self.port, self.buf = spec if isinstance(spec, BlePort) else Port(spec), bytearray()
        self.port.write(b"\x03")  # closes the radio's text terminal, if it has the cable
        time.sleep(0.3)
        self.hello()
        if not self.port.sock:
            st, _ = self.ask(BAUD, struct.pack("<I", FAST))
            if st:
                raise OSError("рация не перешла на быструю скорость")
            time.sleep(0.05)
            self.port.baud(FAST)
            self.hello()  # within a second, or the radio goes back

    def watched(self):
        return time.monotonic() - self.seen < HERE

    def touch(self):
        self.seen = time.monotonic()
        self.opened.set()

    def await_page(self):
        while not self.watched():
            self.opened.clear()
            self.opened.wait()

    def run(self):
        while True:
            self.await_page()
            specs = [self.spec] if self.spec else [p for w in ("wchusbserial", "usbserial", "SLAB_USB") for p in glob.glob("/dev/cu.%s*" % w)]
            if not specs and self.ble:
                specs = [self.ble]
            if not specs:
                self.state = "Рация не подключена"
                time.sleep(0.3)
                continue
            for spec in specs:
                try:
                    self.connect(spec)
                    self.state = "Рация подключена" + (" по Bluetooth" if self.port.slow else "")
                    self.on = True
                    self.talk()
                    self.state = "Ищу кабель"
                except (OSError, ValueError, termios.error) as e:
                    self.state = "Нет связи с рацией: %s" % e
                finally:
                    self.on = False
                    if self.port:
                        self.port.close()
                        self.port = None
                    if self.ble and not self.ble.open:
                        self.ble = None
            time.sleep(1)

    def talk(self):
        playing, beat, self.note = False, 0.0, ""
        self.fresh.set()
        self.new_weather.set()
        while self.watched():
            self.frames(0.02)
            now, want = time.monotonic(), bool(self.listeners) and not self.port.slow
            if self.listeners and self.port.slow:
                self.note = "По Bluetooth звук не передаётся, нужен кабель"
            if want != playing or now - beat > 3:
                if want or playing:
                    st, _ = self.ask(AUDIO, bytes([want]))  # said again, it keeps the session
                    self.note = "Рация не отдаёт звук (код %d)" % st if st else ""
                else:
                    self.hello()
                playing, beat = want, now
            if self.where and self.fresh.is_set():
                self.fresh.clear()
                lat, lon = self.where
                self.ask(PHONE_POS, struct.pack("<iihHH", round(lat * 1e7), round(lon * 1e7), 0x7FFF, 1000, 0))
                planes, near, self.near, show, self.show = list(self.planes), self.near, None, self.show, False
                if near:
                    planes.sort(key=lambda p: p["reg"] != near["reg"])  # the first in the message is the one told of
                for i in range(0, max(len(planes), 1), 8):
                    flags = show | (2 if near and not i else 0)
                    self.said(self.ask(PLANES, bytes([flags]) + b"".join(map(record, planes[i:i + 8])))[0])
            if self.new_weather.is_set():
                self.new_weather.clear()
                show, self.show_weather = self.show_weather, False
                for i, text in enumerate(self.weather):
                    self.said(self.ask(WEATHER, bytes([i | (0x80 if show and not i else 0)]) + text.encode("cp1251")[:230])[0])

    def said(self, st):
        if st:
            self.note = {2: "В рации прошивка без самолётов и погоды с Mac: поставьте новую",
                         5: "На рации включён PIN: по Bluetooth нужен кабель или рация без PIN"}.get(st, "Рация не приняла данные (код %d)" % st)


def get(url, most=8 << 20):
    q = urllib.request.Request(url, headers={"User-Agent": "radio-map/1"})
    with urllib.request.urlopen(q, timeout=8) as r:
        return r.read(most)


def fetch_weather(radio):
    """The airports' weather every 10 minutes, the nearest to the place picked first."""
    while True:
        radio.await_page()
        wait = 60
        try:
            raw = get(METAR + ",".join(AIRPORTS), 1 << 16).decode("ascii", "replace")
            now, found = int(time.time()), {}
            for line in raw.splitlines():
                if got := metar(line, now):
                    found[got[0]] = got[1]
            if found:
                radio.metars, wait = found, 600
        except (OSError, ValueError):
            pass  # the last one stays: it says its time
        order(radio)
        time.sleep(wait)


def order(radio):
    where = radio.where or (55.75, 37.62)
    radio.weather = [radio.metars[k] for k in sorted(radio.metars, key=lambda k: distance(*where, *AIRPORTS[k][1:]))]
    radio.new_weather.set()


def fetch(radio):
    """The aircraft around the place picked, every 10 s."""
    told = {}
    while True:
        radio.await_page()
        radio.changed.clear()
        where = radio.where
        if where:
            for url in SOURCES:
                try:
                    planes = nearest(json.loads(get(url.format(*where))), *where)
                except (OSError, ValueError, AttributeError):
                    radio.source = "Нет данных о самолётах: проверьте интернет"
                    continue
                if radio.where == where:
                    radio.near = worth(planes, radio.radius, radio.flight, told, time.monotonic()) or radio.near
                    planes.sort(key=lambda p: not (is_flight(p, radio.flight) or p is radio.near))  # these always go
                    radio.planes = sorted(planes[:ON_MAP], key=lambda p: p["km"])
                    radio.source = url.split("/")[2]
                    radio.fresh.set()
                break
        time.sleep(1)  # the sources are free: no faster than this, whatever is pressed
        radio.changed.wait(9)


PAGE = """<!DOCTYPE html><html lang=ru><meta charset=utf-8><meta name=viewport content="width=device-width"><title>Рация</title><style>
:root{color-scheme:light dark;--line:#8883;--dim:light-dark(#5c5c5c,#a3a3a3);--on:light-dark(#0b57d0,#8ab4f8);--good:light-dark(#18794e,#5bd38d);--bad:light-dark(#b3261e,#ffb4ab)}
body{font:16px/1.45 system-ui;max-width:46rem;margin:1.5rem auto 3rem;padding:0 1rem}
h1{font-size:1.5rem;margin:0}h2{font-size:1.1rem;margin:0 0 .6rem}p{margin:.6rem 0}
section{margin-top:1.2rem;padding-top:1.2rem;border-top:1px solid var(--line)}
.row{display:flex;flex-wrap:wrap;gap:.5rem 1rem;align-items:center}
button,select,input{font:inherit;padding:.4rem .7rem}input:not([type=range]){width:7rem;box-sizing:border-box}
[hidden]{display:none!important}.dim{color:var(--dim)}
#state::before{content:"";display:inline-block;width:.65rem;height:.65rem;border-radius:50%;margin-right:.5rem;background:var(--dim)}#state.on::before{background:var(--good)}
#note{color:var(--bad)}#note:empty{display:none}
#scroll{overflow-x:auto}table{border-collapse:collapse;width:100%;font-variant-numeric:tabular-nums}
td,th{text-align:left;padding:.35rem .5rem;border-bottom:1px solid var(--line);white-space:nowrap}th{font-weight:500;color:var(--dim)}
td:nth-child(n+3),th:nth-child(n+3){text-align:right}.hit td{font-weight:600;color:var(--on)}
#weather{display:grid;grid-template-columns:repeat(auto-fill,minmax(17rem,1fr));gap:1rem 1.5rem}#weather p{margin:0;white-space:pre-line}</style>
<h1>Рация</h1>
<div class=row><p id=state role=status>Подключаюсь к программе…</p><button id=ble>Подключить по Bluetooth</button><span id=blestate role=status class=dim></span></div>
<p id=note role=alert></p>
<section><h2>Звук</h2><div class=row><button id=play>Слушать</button><label class=row>Громкость <input id=vol type=range min=0 max=2 step=.05 value=1></label></div></section>
<section><h2>Самолёты</h2><div class=row><label>Место <select id=city><option value="">выберите<option value="55.75,37.62">Москва<option value="43.32,45.70">Грозный<option value=own>координаты</select></label>
<span id=own class=row hidden><label>Широта <input id=lat inputmode=decimal></label><label>Долгота <input id=lon inputmode=decimal></label><button id=set>Задать</button></span>
<button id=map class=radio>Показать карту на рации</button></div>
<div class=row style="margin-top:.6rem"><label>Сигнал, если ближе <input id=radius inputmode=decimal> км</label><label>или появился рейс <input id=flight placeholder=SU1234 maxlength=12 autocapitalize=characters spellcheck=false></label></div>
<p id=watching class=dim role=status></p>
<div id=scroll><table id=table hidden><thead><tr><th>Рейс<th>Борт<th>Км<th>Высота, м<th>Км/ч</thead><tbody id=list></tbody></table></div><p id=src class=dim></p></section>
<section><h2>Погода</h2><div id=weather></div><p><button id=wx class=radio>Показать погоду на рации</button></p></section>
<script>
const $=i=>document.getElementById(i),put=(i,t)=>{if($(i).textContent!=t)$(i).textContent=t};
const post=async o=>{try{await fetch('/set',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(o)})}catch(e){}tick()};
let wrong='';
const place=v=>{const[a,b]=v.split(',').map(Number);if(!v||!(Math.abs(a)<=90&&Math.abs(b)<=180)){wrong='Проверьте координаты';return tick()}
 wrong='';localStorage.place=v;post({where:[a,b]})};
const num=i=>$(i).value.trim().replace(',','.');
$('city').onchange=e=>{const v=e.target.value;$('own').hidden=v!='own';if(v&&v!='own')place(v)};
$('set').onclick=()=>place((num('lat')||'x')+','+(num('lon')||'x'));
$('wx').onclick=()=>post({weather:true});$('map').onclick=()=>post({show:true});
const watch=()=>{const r=Math.min(300,parseFloat(num('radius'))||0),f=$('flight').value.trim().toUpperCase();$('radius').value=r>0?r:'';$('flight').value=f;
 const w=[];if(r>0)w.push('самолёт ближе '+r+' км');if(f)w.push('рейс '+f);put('watching',w.length?'Рация подаст сигнал: '+w.join(' или ')+'.':'Сигнал выключен.');
 localStorage.radius=r;localStorage.flight=f;post({radius:r,flight:f})};
$('radius').onchange=$('flight').onchange=watch;
$('ble').onclick=async()=>{const say=m=>put('blestate',m);
 if(!navigator.bluetooth)return say('Этот браузер не умеет Bluetooth. Откройте страницу в Chrome или Edge.');
 let dev;try{dev=await navigator.bluetooth.requestDevice({filters:[{namePrefix:'walkie-talkie'},{services:[0xffe0]}],optionalServices:[0xffe0]});
  say('Подключаюсь…');const c=await(await(await dev.gatt.connect()).getPrimaryService(0xffe0)).getCharacteristic(0xffe1),off=new AbortController;
  dev.addEventListener('gattserverdisconnected',()=>off.abort());
  let sent=Promise.resolve();c.addEventListener('characteristicvaluechanged',e=>{const v=e.target.value,b=new Uint8Array(v.buffer.slice(v.byteOffset,v.byteOffset+v.byteLength));sent=sent.then(()=>fetch('/ble',{method:'POST',body:b})).catch(()=>{})});
  await c.startNotifications();
  const r=(await fetch('/ble',{signal:off.signal})).body.getReader();$('ble').disabled=true;say('');
  for(;;){const{done,value}=await r.read();if(done)break;for(let i=0;i<value.length;i+=20)await c.writeValueWithoutResponse(value.slice(i,i+20))}
 }catch(e){if(e.name=='NotFoundError')return say('Рация не выбрана.')}
 if(dev&&dev.gatt.connected)dev.gatt.disconnect();$('ble').disabled=false;say('Bluetooth отключён.')};
addEventListener('pagehide',()=>navigator.sendBeacon('/bye'));
let ctx,gain,stop;
$('vol').value=localStorage.vol||1;$('vol').oninput=()=>{localStorage.vol=$('vol').value;if(gain)gain.gain.value=$('vol').value};
$('play').onclick=async()=>{if(stop)return stop.abort();
 stop=new AbortController;$('play').textContent='Остановить';ctx=new AudioContext;gain=ctx.createGain();gain.gain.value=$('vol').value;gain.connect(ctx.destination);
 let at=0,left=new Uint8Array;
 try{const r=(await fetch('/audio',{signal:stop.signal})).body.getReader();
  for(;;){const{done,value}=await r.read();if(done)break;
   const b=new Uint8Array(left.length+value.length);b.set(left);b.set(value,left.length);const n=b.length>>1;left=b.slice(n*2);if(!n)continue;
   if(at>ctx.currentTime+1)continue;
   const v=new DataView(b.buffer),a=ctx.createBuffer(1,n,12000),d=a.getChannelData(0);for(let i=0;i<n;i++)d[i]=v.getInt16(i*2,true)/32768;
   if(at<ctx.currentTime)at=ctx.currentTime+.15;
   const s=ctx.createBufferSource();s.buffer=a;s.connect(gain);s.start(at);at+=n/12000}}catch(e){}
 ctx.close();gain=stop=null;$('play').textContent='Слушать'};
let timer,last='';
const draw=s=>{put('state',s.state);$('state').className=s.on?'on':'';put('note',wrong||s.note);$('ble').hidden=s.on&&!s.state.includes('Bluetooth');
 for(const b of document.querySelectorAll('.radio')){b.disabled=!s.on||b.id=='map'&&!s.where;b.title=s.on?'':'Сначала подключите рацию'}
 $('table').hidden=!s.planes.length;
 put('src',!s.where?'Выберите место, и здесь появятся самолёты вокруг него.':!s.source?'Загружаю…':s.planes.length?'Источник: '+s.source:s.source.includes('.')?'Рядом никто не летит. Источник: '+s.source:s.source);
 const cell=n=>typeof n=='number'?n.toLocaleString('ru'):n||'—';
 $('list').replaceChildren(...s.planes.map(p=>{const r=document.createElement('tr');if(p.hit)r.className='hit';for(const v of[p.flight,p.reg,p.km,p.alt,p.kmh])r.insertCell().textContent=cell(v);return r}));
 $('weather').replaceChildren(...(s.weather.length?s.weather:['Загружаю…']).map(w=>{const p=document.createElement('p'),[h,...t]=w.split('\\n'),b=document.createElement(t.length?'b':'span');b.textContent=h;p.append(b,t.length?'\\n'+t.join('\\n'):'');return p}))};
const tick=async()=>{clearTimeout(timer);try{const t=await(await fetch('/state')).text();if(t+wrong!=last){last=t+wrong;draw(JSON.parse(t))}}
 catch(e){last='';put('state','Программа на Mac остановлена');$('state').className=''}clearTimeout(timer);timer=setTimeout(tick,500)};
document.onvisibilitychange=()=>document.hidden||tick();
$('radius').value=localStorage.radius>0?localStorage.radius:'';$('flight').value=localStorage.flight||'';watch();
if(localStorage.place){const v=localStorage.place,c=$('city');c.value=v;if(c.value!=v){c.value='own';$('own').hidden=false;[$('lat').value,$('lon').value]=v.split(',')}place(v)}
</script></html>"""


def handler(radio):
    class Web(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def ours(self):
            """Only this page: another site's (by its Origin, or by a name of its own for this address) is refused."""
            host = "127.0.0.1:%d" % self.server.server_port
            if self.headers.get("Host") == host and self.headers.get("Origin") in (None, "http://" + host):
                return True
            self.send_error(403)

        def give(self, kind, body):
            self.send_response(200)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            if not self.ours():
                return
            if self.path == "/":
                self.give("text/html; charset=utf-8", PAGE.encode())
            elif self.path == "/state":
                radio.touch()
                planes = [dict(p, hit=is_flight(p, radio.flight) or p["km"] < radio.radius) for p in radio.planes]
                s = {"state": radio.state, "on": radio.on, "note": radio.note, "where": radio.where, "planes": planes,
                     "source": radio.source, "weather": radio.weather}
                self.give("application/json", json.dumps(s).encode())
            elif self.path == "/audio":
                self.audio()
            elif self.path == "/ble":
                self.ble()
            else:
                self.send_error(404)

        def audio(self):
            q = collections.deque(maxlen=60)  # a second: a page that lags loses sound, not time
            radio.listeners.append(q)
            try:
                self.send_response(200)
                self.send_header("Content-Type", "application/octet-stream")
                self.end_headers()
                last = time.monotonic()
                while True:
                    b = b"".join(q.popleft() for _ in range(len(q)))
                    if not b and time.monotonic() - last > 1:
                        b = b"\0\0"  # a silent sample: finds out that the page has gone
                    if b:
                        self.wfile.write(b)
                        last = time.monotonic()
                    time.sleep(0.02)
            except OSError:
                pass
            finally:
                radio.listeners[:] = [x for x in radio.listeners if x is not q]

        def ble(self):
            """To the radio over the page's Bluetooth: 20 bytes at a time, no faster than its module takes them."""
            port = radio.ble = BlePort()
            try:
                self.send_response(200)
                self.send_header("Content-Type", "application/octet-stream")
                self.end_headers()
                while port.open:
                    if port.out:
                        self.wfile.write(port.out.popleft())
                    time.sleep(0.025)
            except OSError:
                pass
            finally:
                port.close()
                if radio.ble is port:
                    radio.ble = None

        def do_POST(self):
            if not self.ours():
                return
            try:
                body = self.rfile.read(max(0, min(int(self.headers.get("Content-Length") or 0), 1000)))
                if self.path == "/bye":
                    radio.seen = min(radio.seen, time.monotonic() - HERE + 3)  # a page only reloaded is back by then
                    return self.give("application/json", b"{}")
                if self.path == "/ble":
                    if radio.ble:
                        radio.ble.put(body)
                    return self.give("application/json", b"{}")
                o = json.loads(body)
                radio.touch()
                if "where" in o:
                    lat, lon = map(float, o["where"])
                    if not (abs(lat) <= 90 and abs(lon) <= 180):
                        raise ValueError
                    if radio.where != (lat, lon):
                        radio.where, radio.planes, radio.source = (lat, lon), [], ""
                        radio.changed.set()
                    order(radio)
                if "radius" in o:
                    radio.radius = max(0.0, min(300.0, float(o["radius"])))
                if "flight" in o:
                    radio.flight = str(o["flight"])[:12]
                    radio.changed.set()
                if o.get("weather"):
                    radio.show_weather = True
                    radio.new_weather.set()
                if o.get("show"):
                    radio.show = True
                    radio.fresh.set()
            except (ValueError, TypeError, AttributeError):
                return self.send_error(400)
            self.give("application/json", b"{}")

    return Web


def selftest():
    for b in (b"", b"\0", b"a\0b", bytes(300), bytes(range(1, 255)) * 2, b"x" * 254):
        assert 0 not in cobs(b) and uncobs(cobs(b)) == b, b
    assert crc16(b"123456789") == 0x29B1
    assert [ulaw(0xFF), ulaw(0x80), ulaw(0)] == [0, 32124, -32124]
    ac = {"r": "RA-73758", "flight": "AFL1975 ", "lat": 56, "lon": 37, "alt_baro": 35000, "gs": 460}
    got = nearest({"ac": [dict(ac, r="FAR", lat=58), ac, dict(ac, alt_baro="ground"), {"lat": None}, dict(ac, lat=95)]}, 55.7, 37)
    assert [p["reg"] for p in got] == ["RA-73758", "FAR"] and got[0]["alt"] == 10668 and got[0]["kmh"] == 852
    assert record(got[0]) == b"AFL1975\0RA-73758" + struct.pack("<iihH", 560000000, 370000000, 1066, 852)
    a, b = dict(got[0], km=5), dict(got[1], km=90, flight="SDM6107")
    told = {}
    assert [(p or {}).get("reg") for p in (worth([a, b], 20, "FV 6107", told, t) for t in (0, 10, 20, 600, 1300))] == ["FAR", "RA-73758", None, None, "FAR"]
    assert bare("SU 0123") == bare("AFL123") and not is_flight(a, "")
    now = 1798705800 + 600  # 2026-12-31 08:40 UTC
    k, text = metar("METAR URMG 310830Z 29006G11MPS 7000 -RA SCT008 BKN025CB M02/M03 Q1026 R26/290295 NOSIG RMK MT OBSC", now)
    assert (k, text) == ("URMG", "Грозный 31.12 11:30\nВетер 290 гр., 6 м/с, порывы 11\nВидимость 7 км\nДавление 1026 гПа, 770 мм\nТемпература -2\n"
                         "Явления: слабый дождь\nНебо: рассеянные облака 240 м, облачно 760 м, грозовые"), text
    assert metar("UUEE 310300Z 18006MPS 9999", now) is None and metar("UUEE junk", now) is None and metar("KJFK 310830Z 1", now) is None
    assert metar("UUEE 312330Z 00000MPS CAVOK 00/M01 Q1000", now + 54000)[1].startswith("Шереметьево 01.01 02:30\nШтиль\nВидимость больше 10 км, ясно")
    text.encode("cp1251")
    print("ok")


def main():
    if "--selftest" in sys.argv:
        return selftest()
    quiet = "--quiet" in sys.argv
    args = [a for a in sys.argv[1:] if a != "--quiet"]
    radio = Radio(args[0] if args else None)
    url = "http://127.0.0.1:%d/" % WEB
    try:
        web = ThreadingHTTPServer(("127.0.0.1", WEB), handler(radio))
    except OSError:
        print("Уже работает:", url)
        return quiet or webbrowser.open(url)
    web.daemon_threads = True
    radio.start()
    for job in (fetch, fetch_weather):
        threading.Thread(target=job, args=(radio,), daemon=True).start()
    print("Страница:", url, "\nЗакончить: Ctrl-C")
    if not quiet:
        webbrowser.open(url)
    try:
        web.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
