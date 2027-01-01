"""Replay the manual against the local Rust build. Run from the repository root."""
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile

ROOT = Path.cwd()
OUT = ROOT / 'target/manual'
DOCS = ROOT / 'docs/manual'
FRAMES = OUT / 'frames'


def replay():
    FRAMES.mkdir(parents=True, exist_ok=True)
    for pattern in ('*.json', '*.txt'):
        for file in FRAMES.glob(pattern):
            file.unlink()
    build = subprocess.check_output([
        'cargo', 'test', '--locked', '--bin', 'radverk', '--no-run', '--message-format=json'
    ], text=True)
    binary, = (item['executable'] for item in map(json.loads, build.splitlines())
               if item.get('executable') and item['profile']['test'])
    for suite in ('demo', 'agents', 'once', 'setup', 'inspection'):
        with tempfile.TemporaryDirectory(dir=OUT) as home:
            config = Path(home) / 'config'
            env = dict(HOME=home, PATH=os.environ['PATH'], RADVERK_CONFIG_DIR=str(config),
                       RADVERK_MANUAL_DIR=home, KRB5CCNAME='FILE:' + home + '/empty-cache')
            run = subprocess.run(
                [binary, '--ignored', 'manual_frames_' + suite, '--test-threads=1'],
                env=env, stdout=subprocess.PIPE, text=True, timeout=60)
            result = run.stdout
            assert run.returncode == 0 and '1 passed' in result, result
            print('PASS', suite)


def commands():
    examples = []
    for page in sorted(DOCS.glob('*.md')):
        source = page.read_text().replace('\\\n', ' ')
        for cmd in re.findall(r'^[ \t]*(radverk .+)$', source, re.M):
            argv = shlex.split(re.split(r' <<| >| &&', cmd)[0])
            if sys.platform != 'linux' and '--secret-service' in argv:
                continue
            examples.append(argv)
    path = OUT / 'commands.json'
    path.write_text(json.dumps(examples))
    result = subprocess.check_output(
        ['cargo', 'test', '--locked', '--bin', 'radverk', 'manual_cli_examples', '--', '--ignored'],
        env=dict(os.environ, RADVERK_MANUAL_COMMANDS=str(path)), text=True)
    assert '1 passed' in result, result
    print(f'PASS {len(examples)} CLI examples')


def tools():
    # Only negotiate the protocol and request schemas. Do not invoke any tools.
    subprocess.run(['cargo', 'build', '--locked', '--bin', 'radverk'], check=True)
    with tempfile.TemporaryDirectory(dir=OUT) as home:
        requests = [
            dict(id=1, method='initialize', params=dict(protocolVersion='2025-11-25',
                 capabilities={}, clientInfo=dict(name='manual', version='1'))),
            dict(method='notifications/initialized'),
            dict(id=2, method='tools/list', params={}),
        ]
        lines = ''.join(json.dumps(dict(jsonrpc='2.0', **msg)) + '\n' for msg in requests)
        raw = subprocess.check_output([ROOT / 'target/debug/radverk', 'mcp'], env=dict(HOME=home),
                                      text=True, input=lines, timeout=15)
    advertised = {t['name']: t['inputSchema'] for t in json.loads(raw.splitlines()[-1])['result']['tools']}
    doc = (DOCS / 'agent-mcp.md').read_text().split('## Tool reference')[1].split('\n## ')[0]
    documented = dict(re.findall(r'`(\w+)\(([^)]*)\)`', doc))
    assert advertised.keys() == documented.keys(), advertised.keys() ^ documented.keys()
    for name, args in documented.items():
        fields = set(re.findall(r'\w+', args))
        schema = advertised[name]
        assert fields <= schema['properties'].keys(), name
        assert set(schema.get('required', [])) <= fields | {'profile'}, name
    print(f'PASS {len(advertised)} MCP tool signatures')


def shortcuts():
    # Match the section as well as the key. Several commands reuse the same letter.
    help_text = (ROOT / 'src/help.rs').read_text()
    entries = re.findall(r'entry\(\s*(\w+),\s*"([^"]+)",\s*"([^"]+)"', help_text)
    reference = (DOCS / 'shortcuts.md').read_text().replace('<kbd>', '').replace('</kbd>', '').replace('Space then 1–9', 'Space 1–9')
    names = {'General': 'Navigation', 'Editor': 'SQL editor', 'Rows': 'Row editing',
             'Files': 'Files and library'}
    verified = 0
    for category, key, label in entries:
        name = names.get(category, category)
        if '### '+name+'\n' not in reference:
            continue
        section = reference.split('### '+name+'\n')[1].split('\n#')[0]
        if f'| {label} |' in section:
            assert f'| {key} | {label} |' in section, (name, key, label)
            verified += 1
    assert verified >= 160, verified
    print(f'PASS {verified} shared shortcut descriptions')


def frame_hash(path):
    # Compare glyphs and styling. Omit only volatile timing, process and path fields.
    rows = []
    for row in json.loads(path.read_text()):
        text = ''.join(cell[0] for cell in row)
        if 'examples/' in text or 'PID ' in text or re.search(r'\d+:\d+:\d+|\d+s left|\d+ ms', text):
            text = re.sub(r'/[^│]*?examples/', '/examples/', text)
            text = re.sub(r'PID \d+|\d+:\d+:\d+|\d+s left|\d+ ms', '<variable>', text)
            rows.append(' '.join(text.split()))
        else:
            rows.append(row)
    return digest(json.dumps(rows).encode())


def digest(data):
    return hashlib.sha256(data).hexdigest()


def snapshots():
    # Keep these outcomes independent of the reviewed image and caption hashes.
    outcomes = {
        'setup-objects': ['Auto-copy SQL for lab?', '[CSV]'],
        'setup-recovery': ['T Enable', 'K Keep off', 'Plain text', '30 seconds'],
        'column-3': ['› Field23', 'First columns ↑'],
        'agent-review-2': ['DEV · billing'],
        'agent-review-4': ['Rejected. No SQL sent.'],
        'agent-share-4': ['DEV / Billing', 'Selected SQL (masked)'],
        'once-3': ['EDIT once → #2'],
        'filter-4': ['17/100 rows'],
        'sum-8': ['Sum 318'],
        'compare-5': ['Index Scan', 'Index Seek', '−25990'],
        'project-5': ['CREATE TABLE dbo.Products'],
        'tour-4': ['Johan'],
        'query-5': ['Demo supports only sample queries', 'Unsupported SQL'],
        'help-3': ['x Export CSV, JSON or Excel', 'Ctrl+U Compare Data · Clear search or export path'],
        'routine-2': ['[decimal](12,2) OUTPUT'],
        'execute-4': ['@total decimal(12,2) OUTPUT NULL'],
        'execute-5': ['@p1 = "North"', 'Scroll to review SQL'],
        'execute-6': ['EXEC @rv_return', 'y Execute'],
        'execute-7': ['Last submitted inputs', '"North"'],
        'execute-9': ['@p1 = "South"', 'OUTPUT · NULL'],
        'execute-10': ['Plain text', '1 of 2 fields included'],
        'execute-12': ['Region', 'Enter Recall', 'F2 Replace', 'Del Delete'],
        'execute-13': ['"South"', 'OUTPUT ‹unset›', 'Set recalled'],
        'links-1': ['Possible caller', '[sales].[LegacyReport]', 'Referenced by 1'],
        'links-2': ['Referenced by 1', '[sales].[InvoiceSummary]'],
        'source-5': ['Line 11 / 14'],
        'calls-2': ['Statements · Shop', '+100.0%'],
    }
    for stem, expected in outcomes.items():
        screen = ' '.join((FRAMES / (stem + '.txt')).read_text().split())
        for phrase in expected:
            assert phrase in screen, (stem, phrase)
    manifest = Path('scripts/manual/frames.tsv')
    found = []
    for page in sorted(DOCS.glob('*.md')):
        for tour in re.findall(r'<div class="walkthrough">(.*?)</div>', page.read_text(), re.S):
            start = len(found)
            for image, key, caption in re.findall(r'assets/([^"]+)"><kbd>(.*?)</kbd>(.*?)</a>', tour):
                stem = Path(image).stem
                frame = FRAMES / (stem + '.json')
                asset = (DOCS / 'assets' / image).read_bytes()
                mirror = ROOT / 'website/demo' / image
                if mirror.exists():
                    assert mirror.read_bytes() == asset, image
                found.append([stem, page.stem, str(len(found)-start+1), key, frame_hash(frame),
                              digest(asset), caption.strip()])
            assert len(found) > start, page
    assert len(found) >= 119
    actual = ''.join('\t'.join(step)+'\n' for step in found)
    if '--accept' in sys.argv:
        manifest.write_text(actual)
    else:
        expected = manifest.read_text()
        changes = sorted({line.split('\t')[0] for line in set(actual.splitlines()) ^ set(expected.splitlines())})
        assert actual == expected, f'Review changed frames, step order, keys or captions: {changes}'
    print(f'PASS {len(found)} walkthrough steps')


if __name__ == '__main__':
    OUT.mkdir(parents=True, exist_ok=True)
    commands()
    tools()
    shortcuts()
    if '--cli-only' not in sys.argv:
        replay()
        snapshots()
