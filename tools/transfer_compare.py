"""Rotate optimized transfer probes. Trial zero is warm-up."""
import csv, subprocess, sys, time, threading
from pathlib import Path
import workspace_windows as win

def trial(name, i, out):
    with subprocess.Popen([str(Path('.local/compare')/(name+'.exe')), '--ignored','--exact','release_payloads','--nocapture'],stdout=subprocess.PIPE,text=True,creationflags=subprocess.CREATE_NO_WINDOW) as p:
        samples=[]
        def sample():
            while p.poll() is None:
                try:
                    samples.append((time.perf_counter(),*win.mem(p)[:2],win.cpu(p)))
                except OSError:
                    break
                time.sleep(.002)
        worker=threading.Thread(target=sample)
        worker.start()
        marks=[]
        for line in p.stdout:
            if line.startswith(('BEGIN,','SAMPLE,')):
                marks.append((time.perf_counter(),line.strip().split(',')))
        worker.join()
        assert p.wait()==0 and marks[-1][1][1]=='closed'
        for stamp,fields in marks:
            if fields[0]=='BEGIN':
                start=stamp
                group=fields[1]
            elif fields[1] in ('direct','upload','multipart','upload-gib','download','search','export','closed'):
                series=[s for s in samples if start<=s[0]<=stamp+.005]
                assert series
                out.writerow([i,name,group,*fields[1:],max(s[1] for s in series),max(s[2] for s in series),*series[-1][1:3],round(series[-1][3]-series[0][3],5)])

versions=sys.argv[1:]
assert len(versions)==3
try:
    with Path('measurements/bodies-1-final/transfers.csv').open('w',newline='') as stream:
        writer=csv.writer(stream)
        writer.writerow(['trial','version','group','operation','size','us','peak_ws','peak_commit','last_ws','last_commit','cpu_s'])
        for i in range(11):
            for name in versions[i%3:]+versions[:i%3]:
                trial(name,i,writer)
                stream.flush()
            print(i,flush=True)
finally:
    win.session.cleanup()
    win.u.CloseDesktop(win.t.HANDLE(win.desk))
