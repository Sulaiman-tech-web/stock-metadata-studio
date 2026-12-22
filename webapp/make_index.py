"""Web version index.html from the desktop one (web/index.html stays the single source).

Usage: make_index.py <web/index.html> <out/index.html>
"""
import sys

CSP = (
    "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; "
    "img-src 'self' data: blob:; media-src 'self' blob:; "
    # AI requests go from the browser straight to the provider (any https endpoint, or a local
    # Ollama / LM Studio on this computer).
    "connect-src 'self' https: http://localhost:* http://127.0.0.1:*; "
    "object-src 'none'; base-uri 'none'; form-action 'none'"
)

src, dst = sys.argv[1], sys.argv[2]
html = open(src, encoding="utf-8").read()


def swap(old, new):
    global html
    if html.count(old) != 1:
        sys.exit(f"make_index.py: '{old}' muncul {html.count(old)}x di {src}, harus tepat 1x")
    html = html.replace(old, new)


# Relative URLs: the site may be served from a sub-path (e.g. GitHub Pages /<repo>/).
swap('<link rel="stylesheet" href="/style.css" />', '<link rel="stylesheet" href="style.css" />')
swap('<script src="/app.js"></script>', '<script type="module" src="web-backend.js"></script>')
swap(
    '<meta name="viewport" content="width=device-width, initial-scale=1" />',
    '<meta name="viewport" content="width=device-width, initial-scale=1" />\n'
    f'  <meta http-equiv="Content-Security-Policy" content="{CSP}" />\n'
    '  <meta name="referrer" content="no-referrer" />\n'
    '  <meta name="description" content="Judul, deskripsi &amp; keyword untuk Adobe Stock, Shutterstock, Freepik dan lainnya. AI vision dengan API key Anda sendiri, langsung di browser." />\n'
    '  <link rel="icon" href="favicon.ico" />\n'
    '  <link rel="apple-touch-icon" href="icon.png" />',
)
swap('<title>Stock Metadata Studio</title>', '<title>Stock Metadata Studio — Web</title>')
open(dst, "w", encoding="utf-8").write(html)
