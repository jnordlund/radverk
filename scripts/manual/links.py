"""Check the generated pages, including legacy fragments and download links."""
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote, urlsplit
from zipfile import ZipFile


class Page(HTMLParser):
    def __init__(self, path):
        super().__init__()
        self.ids = set()
        self.links = []
        self.feed(path.read_text())

    def handle_starttag(self, tag, attrs):
        values = dict(attrs)
        if 'id' in values:
            self.ids.add(values['id'])
        if tag in ('a', 'img'):
            self.links.append(values.get('href' if tag == 'a' else 'src', ''))


root = Path('target/site').resolve()
docs = root / 'docs'
pages = {path: Page(path) for path in docs.rglob('index.html')}
assert len(pages) == len(list(Path('docs/manual').glob('*.md')))
for path, page in pages.items():
    for href in page.links:
        url = urlsplit(href)
        if url.netloc or url.scheme or (url.path.startswith('/') and not url.path.startswith('/docs/')):
            continue
        base = root if url.path.startswith('/') else path.parent
        target = (base / unquote(url.path.lstrip('/'))).resolve() if url.path else path
        if target.is_dir():
            target /= 'index.html'
        assert target.is_file(), (path, href)
        if url.fragment and target in pages:
            assert unquote(url.fragment) in pages[target].ids, (path, href)

with ZipFile(docs / 'assets/Store.zip') as archive:
    assert sorted(archive.namelist()) == ['Store/Customers.sql', 'Store/Products.sql', 'Store/Store.sqlproj']
    for name in archive.namelist():
        assert archive.read(name) == (Path('examples') / name).read_bytes(), name

print(f'PASS links on {len(pages)} pages and Store download')
