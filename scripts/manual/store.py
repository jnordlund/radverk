"""Build the offline example download deterministically from the runnable project."""
from pathlib import Path
from zipfile import ZipFile, ZipInfo

with ZipFile('docs/manual/assets/Store.zip', 'w') as archive:
    for name in ('Store.sqlproj', 'Customers.sql', 'Products.sql'):
        source = Path('examples/Store') / name
        archive.writestr(ZipInfo('Store/' + name), source.read_bytes())
