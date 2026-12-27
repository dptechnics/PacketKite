"""Build the same transfer probe against isolated tracked sources."""
from pathlib import Path
import subprocess as sp
import zipfile, io, shutil, sys, json, re
base=Path('.local/compare')
base.mkdir(parents=True,exist_ok=True)
for version in sys.argv[1:]:
    if not re.fullmatch('[a-f0-9]{7,40}',version):
        raise ValueError('Pass a local Git commit hash')
    root=base/version
    with zipfile.ZipFile(io.BytesIO(sp.check_output(['git','archive','--format=zip',version]))) as z:
        z.extractall(root)
    manifest=root/'Cargo.toml'
    manifest.write_text(manifest.read_text().replace('[package]','[package]\nautobins = false').replace('default-run = "packetkite"',''))
    src=Path('tests/payloads.rs').read_text()
    src=src[:src.index('    for n in [1024,')]+ '}\n'
    src=src.replace('("download", 100', '("direct", 100 << 20), ("download", 100').replace('case != "download"', '!matches!(case,"download"|"direct")')
    src=src.replace('let r = if up {','''let dir=tempfile::tempdir().unwrap();
        let r = if case=="direct" {
            plan.save_to(dir.path().join("direct"));
            transport::send(plan).await.unwrap()
        } else if up {''').replace('assert!(r.status.is_success() && r.complete());','''if case=="direct" {
            assert!(r.saved && std::fs::metadata(dir.path().join("direct")).unwrap().len()==n as u64);
            drop(r);
            tokio::time::sleep(Duration::from_millis(80)).await;
            tick("closed",n,Instant::now());
            continue;
        }
        assert!(r.status.is_success() && r.complete());''')
    (root/'tests/compare.rs').write_text(src)
    res=sp.check_output(['cargo','test','--manifest-path',str(root/'Cargo.toml'),'--locked','--release','--test','compare','--no-run','--target-dir','.local/compare/target','--message-format=json'])
    exe=next(x['executable'] for x in map(json.loads,res.splitlines()) if x.get('target',{}).get('name')=='compare' and x.get('executable'))
    shutil.copyfile(exe,base/(version+'.exe'))
