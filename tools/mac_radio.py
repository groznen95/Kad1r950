#!/usr/bin/env python3
"""Самолёты, погода и прогноз для аэропортов на рации, звук с рации на Mac и журнал эфира (папка Kad1r950 в домашней). Ставить ничего не нужно:

    python3 mac_radio.py            найти кабель, открыть страницу в браузере
    python3 mac_radio.py --quiet    не открывать страницу (для автозагрузки): она на http://127.0.0.1:7312/
    python3 mac_radio.py ПОРТ       свой порт (/dev/cu...) или tcp:HOST:PORT симулятора
    python3 mac_radio.py --selftest

Связь по кабелю или, без звука, по Bluetooth: его держит сама страница, поэтому нужен Chrome или Edge.
Самолёты: adsb.lol (данные ODbL), запасной источник adsb.fi. Им уходит только место с точностью до 0,1 градуса.
Маршруты: таблица vrs-standing-data.adsb.lol, туда уходят номера рейсов. Погода: METAR и TAF с aviationweather.gov.
"""
import collections, csv, fcntl, glob, json, math, os, re, select, shutil, socket, struct, subprocess, sys, tempfile, termios, textwrap, threading, time, tty
import urllib.error, urllib.request, wave, webbrowser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HELLO, BAUD, PHONE_POS, AUDIO, AUDIO_DATA, PLANES, PLANE_INFO, WEATHER, STATE, ACARS = 0x01, 0x20, 0x37, 0x56, 0x57, 0x6F, 0x6D, 0x6E, 0x34, 0x39  # ferrite_core::link::msg
FAST = 230_400  # 115200 is too slow for the audio
ON_MAP = 16  # of the radio's 20 places: the rest stay for aircraft heard on ACARS
SOURCES = ("https://api.adsb.lol/v2/point/{:.1f}/{:.1f}/150", "https://opendata.adsb.fi/api/v2/lat/{:.1f}/lon/{:.1f}/dist/150")
METAR, TAF = ("https://aviationweather.gov/api/data/%s?format=raw&ids=" % k for k in ("metar", "taf"))
ROUTE = "https://vrs-standing-data.adsb.lol/routes/%s/%s.json"
SOS = {"7700": "7700 авария", "7600": "7600 нет связи", "7500": "7500 захват"}
PAGES = 15  # of weather and forecasts the radio keeps
AIRPORTS = {k: (n.replace("_", " "), float(a), float(o)) for k, n, a, o in (x.split() for x in """
UNAA Абакан 53.74 91.39; UHMA Анадырь 64.73 177.74; URKA Анапа 45.00 37.35; ULAA Архангельск 64.60 40.72; URWA Астрахань 46.28 48.01;
UNBB Барнаул 53.36 83.54; UEBB Батагай 67.65 134.70; UUOB Белгород 50.64 36.59; USHQ Белоярский 63.69 66.70; UHBB Благовещенск 50.43 127.42;
USDB Бованенково 70.32 68.33; UHNB Богородское 52.38 140.45; UIKB Бодайбо 57.87 114.24; UIBB Братск 56.37 101.70; UUBP Брянск 53.21 34.18;
UWKB Бугульма 54.64 52.80; UHWW Владивосток 43.40 132.15; URMO Владикавказ 43.21 44.61; UUWW Внуково 55.59 37.26; URWW Волгоград 48.78 44.34;
UUYW Воркута 67.49 63.99; UUOO Воронеж 51.81 39.23; URKG Геленджик 44.58 38.01; URMG Грозный 43.39 45.70; UUDD Домодедово 55.41 37.91;
USSS Екатеринбург 56.74 60.80; UNII Енисейск 58.47 92.11; UUBW Жуковский 55.55 38.15; UUBI Иваново 56.94 40.94; UOII Игарка 67.44 86.62;
USII Ижевск 56.83 53.46; UIII Иркутск 52.27 104.40; UHSI Итуруп 45.26 147.96; UWKD Казань 55.61 49.28; UMKK Калининград 54.89 20.60;
UNEE Кемерово 55.27 86.11; USKK Киров 58.50 49.35; USRK Когалым 62.19 74.53; UHKK Комсомольск 50.41 136.93; URKK Краснодар 45.03 39.17;
UNKL Красноярск 56.18 92.49; USUU Курган 55.48 65.42; UUOK Курск 51.75 36.30; UNKY Кызыл 51.67 94.40; UERL Ленск 60.72 114.83;
UHMM Магадан 59.91 150.72; URMS Магас 43.32 45.01; USCM Магнитогорск 53.39 58.76; URML Махачкала 42.82 47.65; UHSM Менделеево 43.96 145.68;
URMM Мин._Воды 44.23 43.08; UERR Мирный 62.53 114.04; ULMM Мурманск 68.78 32.75; UWGG Н._Новгород 56.23 43.79; USMU Н._Уренгой 66.07 76.52;
USMM Надым 65.48 72.70; URMN Нальчик 43.51 43.64; ULAM Нарьян-Мар 67.64 53.12; UELL Нерюнгри 56.91 124.91; USNN Нижневартовск 60.95 76.48;
UWKE Нижнекамск 55.56 52.09; UHNN Николаевск 53.15 140.65; UNWW Новокузнецк 53.81 86.88; UNNT Новосибирск 55.02 82.62;
UHSN Ноглики 51.78 143.14; UOOO Норильск 69.31 87.33; USRO Ноябрьск 63.18 75.27; USHN Нягань 62.11 65.61; UNOO Омск 54.96 73.31;
UWOO Оренбург 51.79 55.46; UWOR Орск 51.07 58.60; UHOO Охотск 59.41 143.06; UHMP Певек 69.78 170.60; UWPP Пенза 53.11 45.02;
USPP Пермь 57.91 56.02; ULLI Петербург 59.80 30.26; ULPB Петрозаводск 61.89 34.15; UHPP Петропавловск 53.17 158.45;
UERP Полярный 66.40 112.03; UHMD Провидения 64.38 -173.24; ULOO Псков 57.78 28.39; URRP Ростов 47.49 39.92; USDD Салехард 66.59 66.61;
UWWW Самара 53.50 50.16; UWPS Саранск 54.13 45.21; UWSG Саратов 51.71 46.17; UNIS Сев.-Енисейск 60.37 93.01; USHS Советский 61.33 63.60;
URSS Сочи 43.45 39.96; UESK Среднеколымск 67.48 153.74; URMT Ставрополь 45.11 42.11; USRR Сургут 61.34 73.41; UUYY Сыктывкар 61.65 50.85;
UEST Тикси 71.70 128.90; USTJ Тобольск 58.06 68.35; UNTT Томск 56.38 85.21; UNIT Тура 64.33 100.43; UOTT Туруханск 65.80 87.94;
USTR Тюмень 57.18 65.33; UIUU Улан-Удэ 51.81 107.44; UWLL Ульяновск 54.27 48.23; UWLW Ульяновск-В. 54.40 48.80; USHU Урай 60.10 64.83;
UITT Усть-Кут 56.86 105.73; UWUU Уфа 54.56 55.87; UUYH Ухта 63.57 53.80; UHHH Хабаровск 48.53 135.19; USHH Ханты-Мансийск 61.03 69.09;
UOHH Хатанга 71.98 102.49; UWKS Чебоксары 56.09 47.35; USCC Челябинск 55.30 61.50; ULWC Череповец 59.27 38.02; UESS Черский 68.74 161.34;
UIAA Чита 52.03 113.31; UHSK Шахтерск 49.19 142.08; UUEE Шереметьево 55.98 37.39; URWI Элиста 46.37 44.33; UHSS Ю.-Сахалинск 46.89 142.72;
UEEE Якутск 62.09 129.77; UUDL Ярославль 57.56 40.16""".split(";"))}
ABROAD = {k: n.replace("_", " ") for k, n in (x.split() for x in """
UMMS Минск; UTTT Ташкент; UTSS Самарканд; UTSB Бухара; UTNU Ургенч; UTFF Фергана; UTFN Наманган; UTFA Андижан; UCFM Бишкек; UCFO Ош;
UTDD Душанбе; UTDL Худжанд; UTDK Куляб; UAAA Алматы; UACC Астана; UAII Шымкент; UATE Актау; UATG Атырау; UATT Актобе; UTAA Ашхабад;
UBBB Баку; UBBG Гянджа; UDYZ Ереван; UDSG Гюмри; UGTB Тбилиси; UGSB Батуми; LTFM Стамбул; LTFJ Стамбул; LTAI Анталья; LTBS Даламан;
LTFE Бодрум; LTBJ Измир; LTAC Анкара; LTFG Газипаша; OMDB Дубай; OMDW Дубай; OMSJ Шарджа; OMAA Абу-Даби; OTHH Доха; OIIE Тегеран;
HEGN Хургада; HESH Шарм-эш-Шейх; HECA Каир; VTBS Бангкок; VTSP Пхукет; VIDP Дели; VOGO Гоа; VOGA Гоа; VCBI Коломбо; VRMM Мале;
VVCR Камрань; ZBAA Пекин; ZBAD Пекин; ZSPD Шанхай; ZGGG Гуанчжоу; ZWWW Урумчи; ZMCK Улан-Батор; LYBE Белград; OEJN Джидда; OERK Эр-Рияд;
OEMA Медина; LLBG Тель-Авив; MUVR Варадеро; MUHA Гавана; FSIA Сейшелы; OOMS Маскат; OBBI Бахрейн; OKKK Кувейт; HAAB Аддис-Абеба;
DAAG Алжир; GMMN Касабланка; RKSI Сеул""".split(";"))}
HOME = os.path.expanduser("~/Kad1r950")  # the journal (not Documents: macOS asks about it, and a program at login has nowhere to ask)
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


def arc(a, b):
    """Kilometres between two places, however far apart."""
    (la, lo), (lb, lp) = (map(math.radians, p) for p in (a, b))
    h = math.sin((lb - la) / 2) ** 2 + math.cos(la) * math.cos(lb) * math.sin((lp - lo) / 2) ** 2
    return 12742 * math.asin(min(1, math.sqrt(h)))


def stops(answer):
    """A flight's airports from the route table: (name, (lat, lon)) each."""
    out = []
    for a in answer.get("_airports") or []:
        k = str(a.get("icao"))
        name = AIRPORTS[k][0] if k in AIRPORTS else ABROAD.get(k) or re.sub(r"[^ -~]", "", str(a.get("location") or k)).split(",")[0].split("(")[0].strip()
        out.append((name, (float(a["lat"]), float(a["lon"]))))
    return out


def route(airports, p):
    """The leg an aircraft is on, or "": the table is wrong at times, so one far off the way is not on it. (Flights from
    Moscow to the south go around by the Volga: 1.4 of the straight way and 200 km more are on it.)"""
    way = lambda leg: arc(leg[0][1], (p["lat"], p["lon"])) + arc((p["lat"], p["lon"]), leg[1][1]) - 1.4 * arc(leg[0][1], leg[1][1])
    a, b = min(zip(airports, airports[1:]), key=way, default=(None, None))
    return "%s-%s" % (a[0], b[0]) if a and way((a, b)) < 200 else ""


def about(p):
    """An aircraft's line under the radio's map, 28 characters: what is wrong, else its type and route, as much as fits."""
    a, _, b = p.get("route", "").partition("-") if p.get("route", "").count("-") == 1 else (p.get("route", ""), "", "")
    for t in (p.get("sos"), " ".join(filter(None, (p["type"], p.get("route")))), p.get("route"), b and "%s в %s" % (p["type"], b), p["type"]):
        if t and len(t) <= 28:
            return t
    return ""


def distress(planes, codes, told, now):
    """Marks those giving a distress code for the second time running (a code being dialled passes through others), and
    gives the ones to tell of; `codes` keeps what each gave."""
    new = []
    for p in planes:
        if p["code"] in SOS and codes.get(p["reg"]) == p["code"]:
            p["sos"] = SOS[p["code"]]
            if now - told.get((p["reg"], p["code"]), -AGAIN) >= AGAIN:
                new.append(p)
            told[p["reg"], p["code"]] = now
    codes.clear()
    codes.update((p["reg"], p["code"]) for p in planes)
    return new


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
            out.append({"flight": name8(a.get("flight")), "reg": reg, "type": name8(a.get("t"))[:4], "code": str(a.get("squawk")), "lat": la, "lon": lo, "km": round(km),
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
WHAT = {"TS": "гроза", "BL": "метель", "DR": "поземок", "RA": "дождь", "SN": "снег", "DZ": "морось",
        "GR": "град", "GS": "крупа", "PL": "ледяной дождь", "SG": "снежные зерна", "FG": "туман", "BR": "дымка", "HZ": "мгла",
        "FU": "дым", "DU": "пыль", "SA": "песок", "SQ": "шквал", "IC": "ледяные иглы", "UP": "осадки"}
WX = re.compile(r"([-+]|VC)?((?:MI|BC|PR|DR|BL|SH|TS|FZ|%s)+)$" % "|".join(k for k in WHAT if k not in ("TS", "BL", "DR")))


def decode(tokens):
    """The wind, the visibility, the pressure, the temperature, the phenomena and the sky in a report's words, in Russian."""
    wind = see = pressure = temp = ""
    wx, sky = [], []
    for w in tokens:
        if g := re.match(r"(\d{3}|VRB)(\d\d)(?:G(\d\d))?(MPS|KT)$", w):
            ms = lambda v: round(int(v) * (0.514 if g[4] == "KT" else 1))
            wind = "Штиль" if g[2] == "00" else "Ветер %s, %d м/с" % ("переменный" if g[1] == "VRB" else "%d гр." % int(g[1]), ms(g[2]))
            wind += ", порывы %d" % ms(g[3]) if g[3] else ""
        elif w == "CAVOK":
            see = "больше 10 км, ясно"
        elif w == "NSW":
            wx.append("без явлений")
        elif w == "NSC":
            sky.append("без значимых облаков")
        elif not see and re.match(r"\d{4}(NDV)?$", w):
            v = int(w[:4])
            see = "больше 10 км" if v == 9999 else "%d м" % v if v < 1000 else ("%.1f км" % (v / 1000)).replace(".0", "").replace(".", ",")
        elif g := re.match(r"(FEW|SCT|BKN|OVC|VV)(\d{3})(CB|TCU)?", w):
            sky.append("%s %d м%s" % (SKY[g[1]], round(int(g[2]) * 30.48, -1), ", грозовые" if g[3] == "CB" else ""))
        elif g := re.match(r"(M?\d\d)/(M?\d\d)?$", w):
            temp = degrees(g[1])
        elif g := re.match(r"Q(\d{4})$", w):
            pressure = "%d гПа, %d мм" % (int(g[1]), round(int(g[1]) * 0.75006))
        elif g := WX.match(w):
            parts, how = [], ""
            for k in re.findall("..", g[2]):
                if k in ("SH", "FZ"):
                    how = {"SH": "ливневой ", "FZ": "переохлажденный "}[k]
                elif k in WHAT and not (parts and parts[-1] in (WHAT["BL"], WHAT["DR"])):  # (a blizzard is of snow)
                    parts.append(how + WHAT[k])
            storm = "гроза, " if len(parts) > 1 and parts[0] == WHAT["TS"] else ""
            what = ", ".join(parts[1:] if storm else parts) or "ливень"
            much = {"-": "слаб", "+": "сильн", "VC": "рядом "}.get(g[1], "")
            wx.append(storm + much + ("ая " if what.startswith(("морось", "метель")) else "ый ") * (g[1] in ("-", "+")) + what)
    return wind, see, pressure, temp, ", ".join(wx), ", ".join(sky[:2])


def degrees(t):
    n = int(t.replace("M", "-"))
    return "%+d" % n if n else "0"


def metar(raw, now):
    """A METAR's airport and its text in Russian, a line each; None: not one of ours, malformed, or over 3 hours old."""
    m = re.match(r"(?:METAR |SPECI )?(?:COR )?([A-Z]{4}) (\d\d)(\d\d)(\d\d)Z (.*)", raw)
    if not m or m[1] not in AIRPORTS:
        return None
    day, at = now - now % 86400, int(m[3]) * 3600 + int(m[4]) * 60
    seen = next((d + at for d in (day, day - 86400) if time.gmtime(d).tm_mday == int(m[2]) and -600 < now - d - at < 3 * 3600), None)
    if seen is None:
        return None
    wind, *rest = decode(re.split(r" (?:RMK|NOSIG|BECMG|TEMPO|=)", m[5])[0].split())
    lines = ["%s %s" % (AIRPORTS[m[1]][0], time.strftime("%d.%m %H:%M", time.localtime(seen))), wind]
    lines += [name + t if t else "" for name, t in zip(("Видимость ", "Давление ", "Температура ", "Явления: ", "Небо: "), rest)]
    return m[1], "\n".join(filter(None, lines))


def taf(raw, now):
    """A forecast's airport and its pages in Russian: until when, the weather, then each change by its hours (the Mac's
    own time); None: not one of ours, malformed or past."""
    m = re.match(r"(?:TAF )?(?:(?:AMD|COR) )*([A-Z]{4}) (?:\d{6}Z )?(\d{4}/\d{4}) (.*)", " ".join(raw.split()))
    if not m or m[1] not in AIRPORTS:
        return None
    day = now - now % 86400

    def when(t):  # day and hour (24: the day's end)
        return next(d + int(t[2:4]) * 3600 for d in range(day - 2 * 86400, day + 4 * 86400, 86400) if time.gmtime(d).tm_mday == int(t[:2]))

    def say(tokens):
        wind, see, _, _, wx, sky = decode(tokens)
        low, high = (next((degrees(w[2:].split("/")[0]) for w in tokens if re.match("T%sM?\\d\\d/" % k, w)), "") for k in "NX")
        temp = "от %s до %s" % (low, high) if low and high else ""
        wind = re.sub(r"гр\., (\d+) м/с, порывы (\d+)", r"гр. \1-\2 м/с", wind[:1].lower() + wind[1:]).replace("гр.,", "гр.")
        return ", ".join(filter(None, (wind, see and "вид. " + see, wx, sky, temp)))

    try:
        start, end = map(when, m[2].split("/"))
        if end <= now or start > now + 86400:
            return None
        first, *changes = re.split(r" (?=FM\d{6}|BECMG|PROB|(?<!PROB\d\d )TEMPO)", " " + m[3])
        clock = lambda t, f="%H": time.strftime(f, time.localtime(t))
        lines = ["Срок до " + clock(end, "%d.%m %H:%M"), "Погода: " + say(first.split())]
        for c in changes:
            hours = re.search(r" (\d{4})/(\d{4})", c)
            a, b = (when(hours[1]), when(hours[2])) if hours else (when(c[2:6]), end)
            text = say(c.split())
            if b > now and text:
                how = "вероятно %s%%: " % c[4:6] if c.startswith("PROB") else "временами: " if c.startswith("TEMPO") else "станет: "
                lines.append("%s-%s %s%s" % (clock(a), clock(b), how, text))
    except (StopIteration, ValueError, IndexError):
        return None
    # as many lines to a page as the radio keeps (230 characters) and its screen has room for (19 beside a line's name)
    pages, high = [], 999
    for line in lines:
        tall = 17 * len(textwrap.wrap(line.partition(" ")[2], 19)) + 9
        if high + tall > 250 or len(pages[-1]) + len(line) > 229:
            pages.append(AIRPORTS[m[1]][0] + ", прогноз" + (" %d" % (len(pages) + 1) if pages else ""))
            high = 0
        pages[-1] += "\n" + line
        high += tall
    return m[1], [p[:230] for p in pages]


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


class Journal:
    """What was heard, by days in [`HOME`]: each transmission a WAV, and a table (CSV, for Numbers and Excel) of them, of
    ACARS messages and of aircraft near."""

    def __init__(self):
        self.on, self.since, self.awake = False, 0.0, None
        self.pcm, self.at, self.quiet, self.label, self.slot = [], 0.0, 0.0, None, 0xFF
        self.said = collections.deque(maxlen=30)  # the newest transmissions, for the page
        self.count, self.messages, self.passed, self.near, self.known = 0, 0, 0, {}, collections.deque(maxlen=400)
        self.note = ""

    def switch(self, on):
        if on != self.on:
            if on:
                self.since, self.note = time.time(), ""
                self.awake = subprocess.Popen(["caffeinate", "-i", "-w", str(os.getpid())])  # a Mac asleep hears nothing
            elif self.awake:
                self.awake.terminate()
                self.awake.wait()
            self.on = on

    def row(self, name, head, *cells):
        folder = os.path.join(HOME, time.strftime("%Y-%m-%d"))
        os.makedirs(folder, exist_ok=True)
        path = os.path.join(folder, name + ".csv")
        new = not os.path.exists(path)
        with open(path, "a", encoding="utf-8-sig" if new else "utf-8", newline="") as f:
            w = csv.writer(f, delimiter=";")
            if new:
                w.writerow(head)
            # (a cell off the air that starts as a formula stays a text in Excel)
            w.writerow(["'" + c if isinstance(c, str) and c[:1] in ("=", "+", "-", "@") else c for c in cells])

    def sound(self, slot, flags, pcm, now):
        """A block off the radio: silence of 1.5 s, another slot or 10 minutes end a transmission."""
        if self.pcm and (now - self.quiet > 1.5 or (pcm and slot != self.slot) or now - self.at > 600 or not self.on):
            self.end()
        if self.on and pcm and flags & 1 and not flags & 2:  # the squelch is open, and it isn't broadcast radio
            if not self.pcm:
                self.at, self.label, self.slot = now, None, slot
            self.pcm.append(pcm)
            self.quiet = now

    def end(self):
        pcm, self.pcm = b"".join(self.pcm), []
        mhz, name = self.label or ("", "")
        if len(pcm) < 12000:  # half a second: a click
            return
        try:
            if shutil.disk_usage(os.path.dirname(HOME)).free < 1 << 30:
                self.note = "На диске меньше 1 ГБ: звук не записывается"
                return
            folder = os.path.join(HOME, time.strftime("%Y-%m-%d", time.localtime(self.at)))
            os.makedirs(folder, exist_ok=True)
            file = re.sub(r"[^\w .,+-]", "_", ("%s %s %s" % (time.strftime("%H-%M-%S", time.localtime(self.at)), mhz, name)).strip()) + ".wav"
            with wave.open(os.path.join(folder, file), "wb") as w:
                w.setparams((1, 2, 12000, 0, "NONE", ""))
                w.writeframes(pcm)
            long = round(len(pcm) / 24000)
            when = time.strftime("%H:%M:%S", time.localtime(self.at))
            self.row("эфир", ["Время", "МГц", "Канал", "Секунд", "Файл"], when, mhz, name, long, file)
            self.said.appendleft({"id": "%d" % (self.at * 1000), "time": when, "mhz": mhz, "name": name, "s": long, "path": os.path.join(folder, file)})
            self.count, self.note = self.count + 1, ""
        except OSError as e:
            self.note = "Журнал не записан: %s" % e.strerror

    def message(self, m, text, now):
        """An ACARS message as the radio has it ([`ferrite_core::link::acars`])."""
        ago, at = struct.unpack_from("<I", m)[0], struct.unpack_from("<I", m, 13)[0]
        word = lambda a, b: m[a:b].decode("ascii", "replace").strip("\0 .")
        key = (bytes(m[5:7]), bytes(m[17:34]), text)
        if now - ago < self.since or key in self.known:
            return
        self.known.append(key)
        self.row("acars", ["Время", "МГц", "Рейс", "Борт", "Метка", "Ошибка", "Текст"], time.strftime("%H:%M:%S", time.localtime(now - ago)),
                 "%.3f" % (at / 1e5), word(24, 30), word(17, 24), word(5, 7), "да" if m[4] & 1 else "", " ".join(text.decode("cp1251", "replace").split()))
        self.messages += 1

    def planes(self, planes, radius, now):
        """Each aircraft once, at its nearest, when it has gone: 5 minutes out of the radius."""
        for p in planes:
            if p["km"] < (radius or 50):
                was = self.near.get(p["reg"])
                best = was[0] if was and was[0]["km"] <= p["km"] else dict(p, when=time.strftime("%H:%M:%S", time.localtime(now)))
                self.near[p["reg"]] = best, now
        for reg, (p, last) in list(self.near.items()):
            if now - last > 300 or not self.on:
                del self.near[reg]
                self.row("самолеты", ["Ближе всего в", "Рейс", "Борт", "Км", "Высота, м", "Км/ч", "Тип", "Маршрут"], p["when"], p["flight"], p["reg"], p["km"], p["alt"], p["kmh"],
                         p["type"], p.get("route", ""))
                self.passed += 1


def heard_on(state, slot):
    """The frequency and the channel's name of a slot in the radio's state."""
    if slot > 2:
        return "", "КВ"  # HF mode's receiver
    at = 16 + 29 * slot
    if len(state) < at + 29:
        return "", ""
    return "%.3f" % (struct.unpack_from("<I", state, at + 5)[0] / 1e5), state[at + 13:at + 29].split(b"\0")[0].decode("cp1251", "replace").strip()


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
        self.ble = None  # the page's Bluetooth
        self.seen = -HERE  # when the page last asked: without it the cable is left to others
        self.opened, self.changed = threading.Event(), threading.Event()  # the page is there; it asks for other aircraft
        self.on = False
        self.radius, self.flight, self.near = 0, "", None  # to tell of; the aircraft to tell of now
        self.sos, self.routes = [], {}  # in distress, to tell of now; flights' airports ([`stops`]), as looked up
        self.weather, self.show_weather, self.new_weather = [], False, threading.Event()
        self.moved = threading.Event()  # another place: its airports' weather
        self.journal, self.acars = Journal(), None  # ACARS's list as last read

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
                self.journal.sound(f[4], f[5], pcm, time.time())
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
        return self.journal.on or time.monotonic() - self.seen < HERE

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
                    self.journal.end()
                    if self.port:
                        self.port.close()
                        self.port = None
                    if self.ble and not self.ble.open:
                        self.ble = None
            time.sleep(1)

    def talk(self):
        playing, beat, self.note, looked, self.acars = False, 0.0, "", 0.0, None
        self.fresh.set()
        self.new_weather.set()
        told = {}  # what the radio has of each aircraft
        while self.watched():
            self.frames(0.02)
            self.journal.sound(0xFF, 0, b"", time.time())  # time passes for it without a block too
            now, want = time.monotonic(), (bool(self.listeners) or self.journal.on) and not self.port.slow
            if (self.listeners or self.journal.on) and self.port.slow:
                self.note = "По Bluetooth звук не передаётся, нужен кабель"
            if want != playing or now - beat > 3:
                if want or playing:
                    st, _ = self.ask(AUDIO, bytes([want]))  # said again, it keeps the session
                    self.note = "Рация не отдаёт звук (код %d)" % st if st else ""
                else:
                    self.hello()
                playing, beat = want, now
            if self.journal.pcm and not self.journal.label:
                self.journal.label = heard_on(self.ask(STATE)[1], self.journal.slot)
            if self.journal.on and now - looked > 5:
                looked = now
                self.read_acars()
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
                alarms = {self.sos.pop()["reg"] for _ in range(len(self.sos))}
                told = {p["reg"]: told.get(p["reg"], "") for p in planes}
                for p in planes:
                    text = about(p)
                    if p["reg"] in alarms or text != told[p["reg"]]:
                        st, _ = self.ask(PLANE_INFO, struct.pack("<B8s", p["reg"] in alarms, p["reg"].encode()) + text.encode("cp1251"))
                        told[p["reg"]] = text if not st else ""
            if self.new_weather.is_set():
                self.new_weather.clear()
                show, self.show_weather = self.show_weather, False
                for i, text in enumerate((self.weather + [""] * PAGES)[:PAGES]):
                    self.said(self.ask(WEATHER, bytes([i | (0x80 if show and not i else 0)]) + text.encode("cp1251")[:230])[0])

    def read_acars(self):
        st, head = self.ask(ACARS)
        if st or len(head) < 10 or head[5:10] == self.acars:
            return
        for i in range(head[5]):
            text, size, first = b"", 1, None
            while len(text) < size:
                st, a = self.ask(ACARS, struct.pack("<BH", i, len(text)))
                if st or len(a) < 46 or a[5:10] != head[5:10]:
                    return  # the list changed under it: again in 5 s
                first, size = first or a[10:46], struct.unpack_from("<H", a, 44)[0]
                if not a[46:]:
                    break
                text += a[46:]
            self.journal.message(first, text, time.time())
        self.acars = head[5:10]

    def said(self, st):
        if st:
            self.note = {2: "В рации прошивка без самолётов и погоды с Mac: поставьте новую",
                         5: "На рации включён PIN: по Bluetooth нужен кабель или рация без PIN"}.get(st, "Рация не приняла данные (код %d)" % st)


def get(url, most=8 << 20):
    q = urllib.request.Request(url, headers={"User-Agent": "radio-map/1"})
    with urllib.request.urlopen(q, timeout=8) as r:
        return r.read(most)


def fetch_weather(radio):
    """The weather of the 5 airports nearest to the place picked that give it, and their forecasts, every 10 minutes."""
    while True:
        radio.await_page()
        radio.moved.clear()
        where, wait = radio.where or (55.75, 37.62), 15
        near = sorted(AIRPORTS, key=lambda k: distance(*where, *AIRPORTS[k][1:]))[:25]
        try:
            raw = get(METAR + ",".join(near), 1 << 16).decode("ascii", "replace")
            now = int(time.time())
            found = dict(got for line in reversed(raw.splitlines()) if (got := metar(line, now)))
            if found:
                near, ahead, wait = [k for k in near if k in found][:5], {}, 600
                try:
                    raw = get(TAF + ",".join(near), 1 << 16).decode("ascii", "replace")
                    ahead = dict(got for one in re.split(r"\n(?=\S)", raw) if (got := taf(one, now)))
                except OSError:
                    wait = 60  # the weather alone
                if not radio.moved.is_set():
                    radio.weather = [t for k in near for t in [found[k]] + ahead.get(k, [])][:PAGES]
                    radio.new_weather.set()
        except (OSError, ValueError):
            pass  # the last one stays: it says its time
        time.sleep(1)
        radio.moved.wait(wait)


def fetch_routes(radio):
    """The airports of the flights shown, each asked once."""
    while True:
        radio.await_page()
        for f in [p["flight"] for p in list(radio.planes)]:
            if f not in radio.routes and re.match(r"[A-Z]{3}\d[0-9A-Z]*$", f):
                try:
                    radio.routes[f] = stops(json.loads(get(ROUTE % (f[:2], f), 1 << 16)))
                except urllib.error.HTTPError as e:
                    if e.code == 404:
                        radio.routes[f] = []  # not in the table
                except (OSError, ValueError, KeyError, TypeError, AttributeError):
                    pass  # again in the next round
                time.sleep(0.3)
        if len(radio.routes) > 3000:
            radio.routes.clear()
        time.sleep(3)


def fetch(radio):
    """The aircraft around the place picked, every 10 s."""
    told, codes, alarmed = {}, {}, {}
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
                    for p in planes:
                        p["route"] = route(radio.routes.get(p["flight"], []), p)
                    sos = distress(planes, codes, alarmed, time.monotonic())
                    if radio.journal.on or radio.journal.near:
                        try:
                            radio.journal.planes(planes, radio.radius, time.time())
                        except OSError as e:
                            radio.journal.note = "Журнал не записан: %s" % e.strerror
                    radio.near = worth(planes, radio.radius, radio.flight, told, time.monotonic()) or radio.near
                    planes.sort(key=lambda p: not (p.get("sos") or is_flight(p, radio.flight) or p is radio.near))  # these always go
                    radio.planes = sorted(planes[:ON_MAP], key=lambda p: p["km"])
                    radio.sos.extend(sos)  # (once they are among the planes: the radio is told of those)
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
#note,#recnote{color:var(--bad)}#note:empty,#recnote:empty{display:none}#player{width:100%;margin-top:.6rem}
.scroll{overflow-x:auto}table{border-collapse:collapse;width:100%;font-variant-numeric:tabular-nums}
td,th{text-align:left;padding:.35rem .5rem;border-bottom:1px solid var(--line);white-space:nowrap}th{font-weight:500;color:var(--dim)}
#table :is(td,th):nth-child(n+3):nth-child(-n+5){text-align:right}.sos td{font-weight:600;color:var(--bad)}.hit td{font-weight:600;color:var(--on)}
#weather{display:grid;grid-template-columns:repeat(auto-fill,minmax(17rem,1fr));gap:1rem 1.5rem}#weather p{margin:0;white-space:pre-line}</style>
<h1>Рация</h1>
<div class=row><p id=state role=status>Подключаюсь к программе…</p><button id=ble>Подключить по Bluetooth</button><span id=blestate role=status class=dim></span></div>
<p id=note role=alert></p>
<section><h2>Звук</h2><div class=row><button id=play>Слушать</button><label class=row>Громкость <input id=vol type=range min=0 max=2 step=.05 value=1></label></div></section>
<section><h2>Журнал эфира</h2><div class=row><button id=rec>Начать запись</button><button id=folder>Открыть папку</button><span id=recstate class=dim role=status></span></div>
<p id=recnote role=alert></p><audio id=player controls hidden></audio><div class=scroll><table id=recs class=left hidden><thead><tr><th>Время<th>МГц<th>Канал<th>Секунд<th></thead><tbody id=said></tbody></table></div>
<p class=dim>Каждая передача сохраняется отдельным файлом, рядом таблицы сообщений ACARS и самолётов ближе 50 км или вашего расстояния. Пока идёт запись, страницу можно закрыть: программа держит кабель, а Mac не засыпает, если не закрывать крышку.</p></section>
<section><h2>Самолёты</h2><div class=row><label>Место <select id=city><option value="">выберите<option value=own>координаты<option value="55.75,37.62">Москва<option value="43.32,45.70">Грозный<optgroup label="Все аэропорты">%AIRPORTS%</optgroup></select></label>
<span id=own class=row hidden><label>Широта <input id=lat inputmode=decimal></label><label>Долгота <input id=lon inputmode=decimal></label><button id=set>Задать</button></span>
<button id=map class=radio>Показать карту на рации</button></div>
<div class=row style="margin-top:.6rem"><label>Сигнал, если ближе <input id=radius inputmode=decimal> км</label><label>или появился рейс <input id=flight placeholder=SU1234 maxlength=12 autocapitalize=characters spellcheck=false></label></div>
<p id=watching class=dim role=status></p><p class=dim>О самолёте с кодом бедствия (7700, 7600, 7500) рация сообщает всегда.</p>
<div class=scroll><table id=table hidden><thead><tr><th>Рейс<th>Борт<th>Км<th>Высота, м<th>Км/ч<th>Тип<th>Маршрут</thead><tbody id=list></tbody></table></div><p id=src class=dim></p></section>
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
$('rec').onclick=()=>post({record:$('rec').dataset.on!='1'});$('folder').onclick=()=>post({folder:true});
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
 const j=s.journal;$('rec').dataset.on=j.on?'1':'';put('rec',j.on?'Остановить запись':'Начать запись');$('folder').disabled=!j.any;put('recnote',j.note);
 put('recstate',(j.on?(s.on?'Идёт запись. ':'Запись начнётся, когда подключится рация. '):'')+(j.count||j.messages||j.passed?'Переговоров: '+j.count+', ACARS: '+j.messages+', самолётов: '+j.passed:''));
 $('recs').hidden=!j.said.length;const ids=j.said.map(r=>r.id).join();
 if($('said').dataset.ids!=ids){$('said').dataset.ids=ids;$('said').replaceChildren(...j.said.map(r=>{const t=document.createElement('tr');for(const v of[r.time,r.mhz||'—',r.name||'—',r.s])t.insertCell().textContent=v;
  const b=document.createElement('button');b.textContent='Слушать';b.setAttribute('aria-label','Слушать запись '+r.time);b.onclick=()=>{$('player').hidden=false;$('player').src='/rec/'+r.id;$('player').play()};t.insertCell().append(b);return t}))}
 $('table').hidden=!s.planes.length;
 put('src',!s.where?'Выберите место, и здесь появятся самолёты вокруг него.':!s.source?'Загружаю…':s.planes.length?'Источник: '+s.source:s.source.includes('.')?'Рядом никто не летит. Источник: '+s.source:s.source);
 const cell=n=>typeof n=='number'?n.toLocaleString('ru'):n||'—';
 $('list').replaceChildren(...s.planes.map(p=>{const r=document.createElement('tr');if(p.sos||p.hit)r.className=p.sos?'sos':'hit';for(const v of[p.flight,p.reg,p.km,p.alt,p.kmh,p.type,[p.sos,p.route].filter(Boolean).join(', ')])r.insertCell().textContent=cell(v);return r}));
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
                options = "".join('<option value="%.2f,%.2f">%s' % (a, o, n) for n, a, o in sorted(AIRPORTS.values()))
                self.give("text/html; charset=utf-8", PAGE.replace("%AIRPORTS%", options).encode())
            elif self.path == "/state":
                radio.touch()
                planes = [dict(p, hit=is_flight(p, radio.flight) or p["km"] < radio.radius) for p in radio.planes]
                s = {"state": radio.state, "on": radio.on, "note": radio.note, "where": radio.where, "planes": planes,
                     "source": radio.source, "weather": radio.weather}
                j = radio.journal
                s["journal"] = {"on": j.on, "note": j.note, "count": j.count, "messages": j.messages, "passed": j.passed, "any": os.path.isdir(HOME),
                                "said": [{k: v for k, v in r.items() if k != "path"} for r in list(j.said)]}
                self.give("application/json", json.dumps(s).encode())
            elif self.path == "/audio":
                self.audio()
            elif self.path.startswith("/rec/"):
                self.recording(self.path[5:])
            elif self.path == "/ble":
                self.ble()
            else:
                self.send_error(404)

        def recording(self, key):
            """One of the newest transmissions, by its number: never a path from outside. (Safari plays only what it can ask for in parts.)"""
            path = next((r["path"] for r in list(radio.journal.said) if r["id"] == key), None)
            try:
                with open(path or "", "rb") as f:
                    body = f.read()
            except OSError:
                return self.send_error(404)
            m, whole = re.match(r"bytes=(\d+)-(\d*)$", self.headers.get("Range") or ""), len(body)
            if not m or int(m[1]) >= whole:
                return self.give("audio/wav", body)
            a, b = int(m[1]), min(int(m[2] or whole), whole - 1)
            self.send_response(206)
            for k, v in (("Content-Type", "audio/wav"), ("Content-Range", "bytes %d-%d/%d" % (a, b, whole)), ("Content-Length", str(max(0, b + 1 - a)))):
                self.send_header(k, v)
            self.end_headers()
            self.wfile.write(body[a:b + 1])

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
                        radio.weather = []
                        radio.moved.set()
                if "radius" in o:
                    radio.radius = max(0.0, min(300.0, float(o["radius"])))
                if "flight" in o:
                    radio.flight = str(o["flight"])[:12]
                    radio.changed.set()
                if "record" in o:
                    radio.journal.switch(bool(o["record"]))
                if o.get("folder") and os.path.isdir(HOME):
                    subprocess.run(["open", HOME])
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


def selftest_journal():
    global HOME
    with tempfile.TemporaryDirectory() as d:
        HOME, j, now = os.path.join(d, "J"), Journal(), time.time()
        block = b"\1\2" * 192
        j.sound(0, 1, block, now)
        assert not j.pcm  # off
        j.on = True
        state = bytes(16) + bytes(29) + bytes(5) + struct.pack("<I", 12_150_000) + bytes(4) + "Вышка: 1".encode("cp1251").ljust(16, b"\0") + bytes(29)
        for i in range(100):
            j.sound(1, 1, block, now + i * .016)
        j.label = heard_on(state, 1)
        j.sound(1, 0, b"", now + 2)  # a gap inside a transmission
        j.sound(1, 1, block, now + 2.5)
        j.sound(0xFF, 0, b"", now + 4.1)
        j.sound(2, 3, block, now + 5)  # broadcast radio
        j.sound(1, 1, block, now + 6)
        j.sound(0xFF, 0, b"", now + 9)  # a click
        assert j.count == 1 and not j.pcm and j.said[0]["mhz"] == "121.500" and j.said[0]["name"] == "Вышка: 1", j.said
        with wave.open(j.said[0]["path"]) as w:
            assert (w.getframerate(), w.getnframes()) == (12000, 101 * 192)
        m = struct.pack("<I", 5) + b"\0H1" + bytes(6) + struct.pack("<I", 13_172_500) + b"RA73001SU0123M01A" + bytes(2)
        for _ in range(2):
            j.message(m, b"=2+3\r\nTEXT", now)
        p = {"flight": "AFL1", "reg": "RA-1", "km": 9, "alt": 1000, "kmh": 400, "type": "B738"}
        j.planes([p, dict(p, reg="FAR", km=80)], 0, now)
        j.planes([dict(p, km=4)], 0, now + 60)
        j.planes([dict(p, km=30)], 0, now + 120)
        j.planes([], 0, now + 500)
        assert (j.messages, j.passed) == (1, 1)
        rows = {}
        for f in glob.glob(HOME + "/*/*.csv"):
            with open(f, encoding="utf-8-sig") as t:
                rows[os.path.basename(f)] = list(csv.reader(t, delimiter=";"))
        assert rows["эфир.csv"][1][1:4] == ["121.500", "Вышка: 1", "2"], rows
        assert rows["acars.csv"][1][1:] == ["131.725", "SU0123", "RA73001", "H1", "", "'=2+3 TEXT"], rows
        assert rows["самолеты.csv"][1][1:4] == ["AFL1", "RA-1", "4"] and len(rows["самолеты.csv"]) == 2, rows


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
    table = {"_airports": [{"icao": "UUEE", "lat": 55.97, "lon": 37.41}, {"icao": "URSS", "lat": 43.45, "lon": 39.95}, {"icao": "XXXX", "location": "Zürich, Kloten", "lat": 47.4, "lon": 8.5}]}
    way = stops(table)
    at = lambda la, lo: route(way, {"lat": la, "lon": lo})
    assert [at(56, 37.4), at(51.5, 46), at(46, 25), at(65, 90)] == ["Шереметьево-Сочи", "Шереметьево-Сочи", "Сочи-Zrich", ""] and not route([], a) and not route(way[:1], a)
    b738 = dict(a, type="B738")
    assert about(b738) == "B738" and about(dict(b738, route="Внуково-Грозный")) == "B738 Внуково-Грозный"
    assert about(dict(b738, route="Шереметьево-Екатеринбург")) == "Шереметьево-Екатеринбург" and about(dict(b738, route="Н. Новгород-Ю.-Сахалинск-Итуруп")) == "B738"
    assert about(dict(b738, route="Среднеколымск-Екатеринбург123")) == "B738 в Екатеринбург123"
    codes, told, sos = {}, {}, dict(b738, code="7700")
    assert [len(distress([dict(sos)], codes, told, t)) for t in (0, 10, 20, 500, 1200)] == [0, 1, 0, 0, 1] and not distress([a], codes, told, 9999)
    codes[a["reg"]] = "7700"
    distress([sos], codes, told, 0)
    assert about(sos) == "7700 авария" and all(len(t) <= 28 for t in SOS.values())
    os.environ["TZ"] = "Europe/Moscow"
    time.tzset()
    now = 1798705800 + 600  # 2026-12-31 08:40 UTC
    k, text = metar("METAR URMG 310830Z 29006G11MPS 7000 -RA SCT008 BKN025CB M02/M03 Q1026 R26/290295 NOSIG RMK MT OBSC", now)
    assert (k, text) == ("URMG", "Грозный 31.12 11:30\nВетер 290 гр., 6 м/с, порывы 11\nВидимость 7 км\nДавление 1026 гПа, 770 мм\nТемпература -2\n"
                         "Явления: слабый дождь\nНебо: рассеянные облака 240 м, облачно 760 м, грозовые"), text
    assert metar("UUEE 310300Z 18006MPS 9999", now) is None and metar("UUEE junk", now) is None and metar("KJFK 310830Z 1", now) is None
    assert metar("UUEE 312330Z 00000MPS CAVOK 00/M01 Q1000", now + 54000)[1].startswith("Шереметьево 01.01 02:30\nШтиль\nВидимость больше 10 км, ясно")
    text.encode("cp1251")
    wx = metar("METAR URMG 310830Z 29006MPS 0500 -SHSN BLSN VCSH +TSRA FZFG -DZ M02/M03 Q1026", now)[1]
    assert "слабый ливневой снег, метель, рядом ливень, гроза, сильный дождь, переохлажденный туман, слабая морось" in wx, wx
    k, text = taf("TAF AMD UUDD 310500Z 3106/0112 17006MPS 8000 -SN BKN010 TX02/0110Z TNM01/0120Z\n  TEMPO 3106/3108 0500\n  PROB40 TEMPO 3112/3118 VRB03G13MPS 0300 FG\n"
                  "  BECMG 3122/3124 CAVOK NSW", now)
    assert (k, text) == ("UUDD", ["Домодедово, прогноз\nСрок до 01.01 15:00\nПогода: ветер 170 гр. 6 м/с, вид. 8 км, слабый снег, облачно 300 м, от -1 до +2\n"
                                  "15-21 вероятно 40%: ветер переменный, 3 м/с, порывы 13, вид. 300 м, туман",
                                  "Домодедово, прогноз 2\n01-03 станет: вид. больше 10 км, ясно, без явлений"]), text
    assert "\n10-15 станет: вид. больше 10 км, ясно, без явлений" in taf("TAF UUDD 3106/0112 17006MPS FM010700 CAVOK NSW", now)[1][0]
    for bad in ("TAF UUDD 310500Z NIL", "TAF UUDD 2906/3006 17006MPS", "TAF UUDD 9906/9912 1", "TAF KJFK 3106/0112 1", ""):
        assert taf(bad, now) is None, bad
    for name in [n for n, *_ in AIRPORTS.values()] + list(ABROAD.values()):
        assert len(name) <= 14 and name.encode("cp1251"), name
    selftest_journal()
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
    for job in (fetch, fetch_routes, fetch_weather):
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
