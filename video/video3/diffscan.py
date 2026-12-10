import subprocess, sys, numpy as np
src = sys.argv[1]; thr = float(sys.argv[2]) if len(sys.argv) > 2 else 0.15
w, h = 264, None
p = subprocess.run(["ffprobe","-v","error","-select_streams","v:0","-show_entries","stream=width,height","-of","csv=p=0",src],capture_output=True,text=True).stdout.strip().split(",")
SW, SH = int(p[0]), int(p[1]); h = round(SH*w/SW/2)*2
raw = subprocess.run(["ffmpeg","-v","error","-i",src,"-vf",f"fps=10,scale={w}:{h},format=gray","-f","rawvideo","-"],capture_output=True).stdout
fr = np.frombuffer(raw,np.uint8).reshape(-1,h,w).astype(np.int16)
d = np.abs(np.diff(fr,axis=0)).mean(axis=(1,2))
print(f"{SW}x{SH} frames={len(fr)} dur={len(fr)/10:.1f}")
run=None
for i,v in enumerate(d):
    if v>thr and run is None: run=[i,v]
    elif v>thr: run[1]=max(run[1],v)
    elif run is not None:
        print(f"{(run[0]+1)/10:7.1f}-{(i+1)/10:7.1f}  max {run[1]:.2f}"); run=None
