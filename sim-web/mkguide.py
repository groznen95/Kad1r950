"""The Russian guide as one file: guide.html with its contents list and pictures (guide/*.png) put in.
Usage: mkguide.py OUT.html   (keys.html, the one-page key sheet, needs nothing put in: print it to PDF)"""
import base64, html, pathlib, re, sys

here = pathlib.Path(__file__).parent
page = (here / "guide.html").read_text("utf-8")


def src(name):
    return "data:image/png;base64," + base64.b64encode((here / "guide" / f"{name}.png").read_bytes()).decode()


def figure(m):
    name, caption = m[1], html.escape(m[2])
    return f'<figure><img src="{src(name)}" alt="Экран рации: {caption}" width="216" height="288"><figcaption>{caption}</figcaption></figure>'


def wide(m):
    name, caption = m[1], html.escape(m[2])
    return f'<figure class="wide"><img src="{src(name)}" alt="Экран Console: {caption}"><figcaption>{caption}</figcaption></figure>'


toc = "".join(f'<li><a href="#{i}">{t}</a></li>' for i, t in re.findall(r'<h2 id="(\w+)">(.*?)</h2>', page))
page = re.sub(r"\{\{img (\w+)\|(.*?)\}\}", figure, page.replace("{{toc}}", toc))
page = re.sub(r"\{\{wide (\w+)\|(.*?)\}\}", wide, page)
page = re.sub(r"\{\{src (\w+)\}\}", lambda m: src(m[1]), page)
ids = set(re.findall(r'id="(\w+)"', page))
assert "{{" not in page and set(re.findall(r'href="#(\w+)"', page)) <= ids, "a placeholder or a link without its target"
pathlib.Path(sys.argv[1]).write_text(page, "utf-8")
