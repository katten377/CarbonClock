"""Collect notices from locally downloaded Cargo and npm packages, including build dependencies."""
from pathlib import Path
import json
import sys
import tomllib

registry = Path(sys.argv[1])
lock = tomllib.loads(Path('src-tauri/Cargo.lock').read_text(encoding='utf8'))
deps = {i['name']+'-'+i['version'] for i in lock['package']}
rows, texts = [], {}


def add(name, url, license_id, folder, extra=None):
    files = sorted(f for f in folder.iterdir() if f.is_file() and
                   f.name.upper().startswith(('LICENSE', 'LICENCE', 'COPYING', 'NOTICE', 'UNLICENSE')))
    if extra:
        files.append(extra)
    links = []
    for f in files:
        body = f.read_text(encoding='utf8', errors='replace').strip()
        if body:
            number = texts.setdefault(body, len(texts)+1)
            links.append(f'[{number}](#text-{number})')
    if not links and name.startswith(('is-reference@', 'locate-character@')):
        # npm metadata identifies both the author and MIT license. No separate LICENSE in these tarballs.
        mit = Path('node_modules/magic-string/LICENSE').read_text(encoding='utf8')
        body = 'Copyright (c) Rich Harris\n\n' + mit[mit.index('Permission is hereby granted'):].strip()
        number = texts.setdefault(body, len(texts)+1)
        links.append(f'[{number}](#text-{number})')
    if not links:
        print('See upstream for', name)
    rows.append(f'| [{name}]({url}) | {license_id} | {", ".join(links)} |')


for folder in sorted(registry.glob('*/*')):
    if folder.name not in deps:
        continue
    pkg = tomllib.loads((folder/'Cargo.toml').read_text(encoding='utf8'))['package']
    name, version = pkg['name'], pkg['version']
    extra = None
    if pkg.get('repository', '').rstrip('/') == 'https://github.com/madsmtm/objc2':
        extra = Path('docs/objc2-license.md')
    if name.startswith('webview2-com'):
        extra = Path('docs/WebView2/bindings-MIT.txt')
    if name in ('selectors', 'alloc-stdlib'):
        pattern = 'cssparser-0.*/LICENSE' if name == 'selectors' else 'alloc-no-stdlib-*/LICENSE'
        extra = next(folder.parent.glob(pattern))
    add(folder.name, f'https://crates.io/crates/{name}/{version}', pkg.get('license', ''), folder, extra)

packages = json.loads(Path('node_modules/.package-lock.json').read_text(encoding='utf8'))['packages']
for path, pkg in sorted(packages.items()):
    if pkg.get('dev'):
        continue
    name = path.split('node_modules/')[-1]
    add(name+'@'+pkg['version'], 'https://www.npmjs.com/package/'+name, pkg.get('license', ''), Path(path))

with Path('THIRD_PARTY.md').open('w', encoding='utf8', newline='\n') as out:
    print('# Third-party software\n', file=out)
    print('Inventory of cached Windows and macOS build dependencies and npm production dependencies. '
          'Some packages are build tools only. See NOTICE.md for SQLite and Microsoft WebView2. '
          'Identical license texts are printed once.\n', file=out)
    print('| Package | Declared license | Text |\n|---|---|---|', file=out)
    print(*rows, sep='\n', file=out)
    for body, number in texts.items():
        print(f'\n## Text {number}\n\n````text\n{body}\n````', file=out)
print(len(rows), 'components,', len(texts), 'texts')
