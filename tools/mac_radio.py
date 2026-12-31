#!/usr/bin/env python3
"""Самолёты на карте рации и звук с рации на Mac, по кабелю. Ставить ничего не нужно:

    python3 mac_radio.py            найти кабель, открыть страницу в браузере
    python3 mac_radio.py ПОРТ       свой порт (/dev/cu...) или tcp:HOST:PORT симулятора
    python3 mac_radio.py --selftest

Самолёты: adsb.lol (данные ODbL), запасной источник adsb.fi. Им уходит только место с точностью до 0,1 градуса.
"""
import collections, glob, json, math, os, select, socket, struct, sys, termios, threading, time, tty
import urllib.request, webbrowser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HELLO, BAUD, PHONE_POS, AUDIO, AUDIO_DATA, PLANES = 0x01, 0x20, 0x37, 0x56, 0x57, 0x6F  # ferrite_core::link::msg
FAST = 230_400  # 115200 is too slow for the audio
ON_MAP = 16  # of the radio's 20 places: the rest stay for aircraft heard on ACARS
SOURCES = ("https://api.adsb.lol/v2/point/{:.1f}/{:.1f}/150", "https://opendata.adsb.fi/api/v2/lat/{:.1f}/lon/{:.1f}/dist/150")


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


def nearest(answer, lat, lon):
    """The aircraft in the air nearest to a place, from a source's answer; anything malformed is left out."""
    out = []
    for a in answer.get("ac") or answer.get("aircraft") or []:
        try:
            la, lo, alt = float(a["lat"]), float(a["lon"]), a.get("alt_baro")
            reg = name8(a.get("r")) or name8(a.get("hex"))
            if alt == "ground" or not reg or abs(la) > 90 or abs(lo) > 180 or float(a.get("seen_pos") or 0) > 60:
                continue
            km = math.hypot(la - lat, (lo - lon) * math.cos(math.radians(lat))) * 111.2
            out.append({"flight": name8(a.get("flight")), "reg": reg, "lat": la, "lon": lo, "km": round(km),
                        "alt": max(-300, min(30000, round(float(alt or 0) * 0.3048))),
                        "kmh": max(0, min(9999, round(float(a.get("gs") or 0) * 1.852)))})
        except (KeyError, TypeError, ValueError, OverflowError):
            continue
    return sorted(out, key=lambda p: p["km"])[:ON_MAP]


def record(p):
    return struct.pack("<8s8siihH", p["flight"].encode(), p["reg"].encode(), round(p["lat"] * 1e7), round(p["lon"] * 1e7),
                       p["alt"] // 10, p["kmh"])


class Port:
    def __init__(self, spec):
        self.sock = None
        if spec.startswith("tcp:"):
            _, host, port = spec.split(":")
            self.sock = socket.create_connection((host, int(port)), timeout=3)
            self.fd = self.sock.fileno()
        else:
            self.fd = os.open(spec, os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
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


class Radio(threading.Thread):
    """The only thread that touches the cable; the web page's threads read and set its plain fields."""

    def __init__(self, spec):
        super().__init__(daemon=True)
        self.spec, self.port, self.buf, self.seq = spec, None, bytearray(), 0
        self.state, self.note, self.planes, self.where = "Ищу кабель", "", [], None
        self.fresh = threading.Event()  # new aircraft to send
        self.show = False
        self.source = ""
        self.listeners = []  # a deque of PCM pieces for each page listening

    def ask(self, ty, payload=b"", wait=1.5):
        """One request; its status and the rest of the answer."""
        self.seq = self.seq + 1 & 255
        body = bytes([ty, self.seq]) + payload
        self.port.write(b"\0" + cobs(body + struct.pack("<H", crc16(body))) + b"\0")
        until = time.monotonic() + wait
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
        self.port, self.buf = Port(spec), bytearray()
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

    def run(self):
        while True:
            specs = [self.spec] if self.spec else [p for w in ("wchusbserial", "usbserial", "SLAB_USB") for p in glob.glob("/dev/cu.%s*" % w)]
            if not specs:
                self.state = "Кабель не найден"
            for spec in specs:
                try:
                    self.connect(spec)
                    self.state = "Рация подключена"
                    self.talk()
                except (OSError, ValueError, termios.error) as e:
                    self.state = "Нет связи с рацией: %s" % e
                finally:
                    if self.port:
                        self.port.close()
                        self.port = None
            time.sleep(2)

    def talk(self):
        playing, beat = False, 0.0
        self.fresh.set()
        while True:
            self.frames(0.02)
            now, want = time.monotonic(), bool(self.listeners)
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
                planes, show, self.show = self.planes, self.show, False
                for i in range(0, max(len(planes), 1), 8):
                    st, _ = self.ask(PLANES, bytes([show]) + b"".join(map(record, planes[i:i + 8])))
                    if st:
                        self.note = "В рации прошивка без самолётов с Mac" if st == 2 else "Рация не приняла самолёты (код %d)" % st


def fetch(radio):
    """The aircraft around the place picked, every 10 s."""
    while True:
        where, wait = radio.where, 1
        if where:
            wait = 10
            for url in SOURCES:
                try:
                    q = urllib.request.Request(url.format(*where), headers={"User-Agent": "radio-map/1"})
                    with urllib.request.urlopen(q, timeout=8) as r:
                        radio.planes = nearest(json.loads(r.read(8 << 20)), *where)
                    radio.source = url.split("/")[2]
                    radio.fresh.set()
                    break
                except (OSError, ValueError, AttributeError) as e:
                    radio.source = "нет данных (%s)" % e
        until = time.monotonic() + wait
        while time.monotonic() < until and radio.where == where:
            time.sleep(0.2)


PAGE = """<!DOCTYPE html><html lang=ru><meta charset=utf-8><meta name=viewport content="width=device-width"><title>Рация</title><style>
:root{color-scheme:light dark}body{font:16px system-ui;max-width:44rem;margin:2rem auto;padding:0 1rem}
section{margin:1.5rem 0}button,select,input{font:inherit;padding:.4rem .7rem}input{width:7rem}
table{border-collapse:collapse;width:100%}td,th{text-align:left;padding:.3rem .5rem;border-bottom:1px solid #8884}
td:nth-child(n+3),th:nth-child(n+3){text-align:right}</style>
<h1>Рация</h1><p id=state role=status></p><p id=note role=alert></p>
<section><h2>Звук</h2><button id=play>Слушать</button> <label>Громкость <input id=vol type=range min=0 max=2 step=.05 value=1></label></section>
<section><h2>Самолёты</h2><p><label>Место <select id=city><option value="">выберите<option value="55.75,37.62">Москва<option value="43.32,45.70">Грозный<option value=own>координаты</select></label>
<span id=own hidden><label>Широта <input id=lat inputmode=decimal></label> <label>Долгота <input id=lon inputmode=decimal></label> <button id=set>Задать</button></span></p>
<p><button id=map>Показать карту на рации</button> <span id=src></span></p>
<table><thead><tr><th>Рейс<th>Борт<th>Км<th>Высота, м<th>Км/ч</thead><tbody id=list></tbody></table></section>
<script>
const $=i=>document.getElementById(i),post=o=>fetch('/set',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(o)});
const place=v=>{const[a,b]=v.split(',').map(Number);if(!v||!(Math.abs(a)<=90&&Math.abs(b)<=180))return $('note').textContent='Проверьте координаты';
 localStorage.place=v;post({where:[a,b]})};
const num=i=>$(i).value.trim().replace(',','.');
$('city').onchange=e=>{const v=e.target.value;$('own').hidden=v!='own';if(v&&v!='own')place(v)};
$('set').onclick=()=>place((num('lat')||'x')+','+(num('lon')||'x'));
$('map').onclick=()=>post({show:true});
if(localStorage.place){const v=localStorage.place,c=$('city');c.value=v;if(c.value!=v){c.value='own';$('own').hidden=false;[$('lat').value,$('lon').value]=v.split(',')}place(v)}
let ctx,gain,stop;
$('vol').oninput=()=>{if(gain)gain.gain.value=$('vol').value};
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
const tick=async()=>{try{const s=await(await fetch('/state')).json();$('state').textContent=s.state;$('note').textContent=s.note;$('src').textContent=s.source?'Источник: '+s.source:'';
 $('list').replaceChildren(...s.planes.map(p=>{const r=document.createElement('tr');for(const v of[p.flight||'—',p.reg,p.km,p.alt,p.kmh])r.insertCell().textContent=v;return r}))
 }catch(e){$('state').textContent='Программа на Mac остановлена'}setTimeout(tick,2000)};tick()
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
                s = {"state": radio.state, "note": radio.note, "planes": radio.planes, "source": radio.source}
                self.give("application/json", json.dumps(s).encode())
            elif self.path == "/audio":
                self.audio()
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

        def do_POST(self):
            if not self.ours():
                return
            try:
                o = json.loads(self.rfile.read(min(int(self.headers.get("Content-Length") or 0), 1000)))
                if "where" in o:
                    lat, lon = map(float, o["where"])
                    if not (abs(lat) <= 90 and abs(lon) <= 180):
                        raise ValueError
                    radio.where = lat, lon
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
    print("ok")


def main():
    if "--selftest" in sys.argv:
        return selftest()
    radio = Radio(sys.argv[1] if len(sys.argv) > 1 else None)
    web = ThreadingHTTPServer(("127.0.0.1", int(os.environ.get("RADIO_WEB", 0))), handler(radio))
    web.daemon_threads = True
    radio.start()
    threading.Thread(target=fetch, args=(radio,), daemon=True).start()
    url = "http://127.0.0.1:%d/" % web.server_port
    print("Страница:", url, "\nЗакончить: Ctrl-C")
    if "RADIO_WEB" not in os.environ:
        webbrowser.open(url)
    try:
        web.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
