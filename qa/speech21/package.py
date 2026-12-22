#!/usr/bin/env python3
"""Fetch a pinned RC2 artifact with read-only credentials, then test in a separate step."""
import argparse
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
from zipfile import ZipFile

import verify_speech21 as qa

BASE = 'c4df852cd7a2e54b0f255b610e8e79bf53ebcb96'
PACKAGES = json.loads(Path(__file__).with_name('packages.json').read_text(encoding='ascii'))
ROOT = 'https://api.github.com/repos/moldset-mmc/e-voice/actions/artifacts/'
ENCODER = 'c728fe438b11138d3efd1b710b630eefcae6efbc948d8ebc0f2716424ce8dd6a'
DECODER = 'b3395559eda12c3049efcc76bb994eac8e6acaca300b5d00c7a4b60418c41865'


def require(cond, message):
    if not cond:
        raise ValueError(message)


def download(spec, target):
    token = os.environ.pop('ARTIFACT_READ_TOKEN')
    headers = f'Authorization: Bearer {token}\nAccept: application/vnd.github+json\n'
    url = ROOT + str(spec['artifact_id'])
    cmd = ['curl', '-fsSL', '--proto', '=https', '--proto-redir', '=https', '--retry', '3',
           '--connect-timeout', '30', '--max-time', '900', '--header', '@-']
    meta = json.loads(subprocess.run(cmd + [url], input=headers, text=True,
                                     stdout=subprocess.PIPE, check=True).stdout)
    run = meta['workflow_run']
    require(meta['id'] == spec['artifact_id'] and meta['name'] == spec['artifact_name']
            and not meta['expired'] and run['id'] == spec['run_id'] and run['head_sha'] == BASE
            and meta['digest'] == 'sha256:' + spec['sha256'], 'artifact metadata mismatch')
    subprocess.run(cmd + ['--max-filesize', '1000000000', '-o', str(target), url + '/zip'],
                   input=headers, text=True, check=True)
    require(qa.digest(target) == spec['sha256'], 'archive checksum mismatch')
    print('Pinned RC2 artifact verified', spec['artifact_id'], spec['sha256'])


def unpack(spec, archive):
    require(qa.digest(archive) == spec['sha256'], 'archive checksum mismatch')
    dest = archive.parent / 'extracted'
    dest.mkdir()
    pkg = archive.parent / spec['package']
    if spec['platform'] == 'Darwin':
        # The original producer uses archive:false for its signed .app ZIP.
        archive.rename(pkg)
        subprocess.run(['ditto', '-x', '-k', str(pkg), str(dest)], check=True)
        app = dest/'E-Voice.app'
        exe = app/'Contents/MacOS/EVoice'
        model = app/'Contents/Resources/model'
        subprocess.run(['codesign','--verify','--strict','--deep',str(app)], check=True)
        arch = subprocess.check_output(['lipo','-archs',str(exe)], text=True).strip()
        require(arch == spec['machine'], 'wrong Mach-O architecture')
        subprocess.run(['shasum','-a','256','-c','SHA256SUMS'], cwd=model, check=True)
    else:
        # Each Linux artifact ZIP contains a single DEB or TAR.GZ file.
        with ZipFile(archive) as outer:
            require(outer.namelist() == [pkg.name], 'unexpected Linux ZIP members')
            with outer.open(pkg.name) as src, pkg.open('xb') as out:
                shutil.copyfileobj(src, out)
        if pkg.suffix == '.deb':
            subprocess.run(['dpkg-deb','-x',str(pkg),str(dest)], check=True)
            app = dest/'opt/evoice-ui21'
        else:
            subprocess.run(['tar','-xzf',str(pkg),'-C',str(dest)], check=True)
            app = dest/'evoice-ui21'
        subprocess.run(['sha256sum','-c','SHA256SUMS'], cwd=app, check=True)
        exe = app/'evoice'
        model = app/'model'
        with exe.open('rb') as stream:
            hdr = stream.read(20)
        require(hdr[:6] == b'\x7fELF\x02\x01' and int.from_bytes(hdr[18:20],'little') ==
                {'x86_64':62,'aarch64':183}[spec['machine']], 'wrong ELF architecture')
    require(exe.is_file() and os.access(exe,os.X_OK), 'executable missing')
    require(qa.digest(model/'rnnt_encoder.onnx') == ENCODER and
            qa.digest(model/'rnnt_advance.onnx') == DECODER, 'unrecognized model')
    print('Package SHA-256:', qa.digest(pkg), pkg.name, flush=True)
    return exe, pkg


def test(spec, root):
    require('ARTIFACT_READ_TOKEN' not in os.environ, 'download token not allowed in test step')
    exe, package = unpack(spec, root/'rc2.zip')
    report = qa.verify(exe, root/'recordings/manifest.jsonl', package)
    report.update(source_commit=BASE, workflow_commit=os.environ['GITHUB_SHA'],
                  artifact_id=spec['artifact_id'], artifact_sha256=spec['sha256'],
                  source_run=spec['run_id'])
    # Expose measurements and hashes only. Never emit reference or recognized speech in CI.
    for row in report['checks']:
        for key in ('transcript','reference','source','license'):
            row.pop(key, None)
    report['totals'] = {}
    for mode in qa.MODES:
        group = [r for r in report['checks'] if r['mode']==mode]
        words = sum(r['words'] for r in group)
        complete = len(group)==63 and all(r.get('exit_code')==0 and 'edits' in r for r in group)
        errors = sum(r['edits'] for r in group) if complete else None
        report['totals'][mode] = dict(count=len(group), passed=sum(r['passed'] for r in group),
                                     words=words, edits=errors, wer=errors/words if complete else None)
    (root/'results.json').write_text(json.dumps(report, indent=2)+'\n',encoding='utf-8')
    print(json.dumps(report['totals']), flush=True)
    return 0 if report['passed'] else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['pull','test'])
    parser.add_argument('key', choices=sorted(PACKAGES))
    args = parser.parse_args()
    spec = PACKAGES[args.key]
    require((platform.system(),platform.machine()) == (spec['platform'],spec['machine']),
            'incorrect runner architecture')
    root = Path(os.environ['RUNNER_TEMP']).resolve()
    if args.action == 'pull':
        download(spec,root/'rc2.zip')
        return 0
    return test(spec,root)


if __name__ == '__main__':
    sys.exit(main())
