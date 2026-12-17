"""Summarize composed changes to the actual model crop, not paint callbacks.
Usage: python portrait-motion-report.py <run.csv> ... . No extra dependencies.
"""
import csv, json, math, statistics, sys
from pathlib import Path


def percentile(values, p):
    s = sorted(values)
    if not s: return None
    ix = (len(s)-1)*p
    return round(s[math.floor(ix)]*(1-ix%1) + s[math.ceil(ix)]*(ix%1), 2)


def summarize(path):
    with path.open(encoding="utf-8", newline="") as f:
        rows = list(csv.reader(f))[1:]
    inputs = [(float(t), int(phase), int(x), int(y)) for kind,t,phase,x,y in rows if kind == "input"]
    presents = [(float(t), int(hash_), int(acc)) for kind,t,observed,hash_,acc in rows if kind == "present"]
    changed = [t for (t,h,_), (_,prev,_) in zip(presents[1:],presents) if h != prev]
    result = {"run": path.stem}
    second = ("crossing",2,4850,8550) if any(p==6 for _,p,_,_ in inputs) else ("outside",5,8200,10900)
    for inside,steps,start,stop in [("inside",2,850,4550),second]:
        if not any(phase == steps for _,phase,_,_ in inputs): continue
        updates=[t for t in changed if start <= t <= stop]
        gaps=[b-a for a,b in zip(updates,updates[1:])]
        if len(gaps)<8: raise ValueError(f"{path}: no valid moving portrait in {inside}; not a pass")
        # A step is preceded by a hold, so the first changed portrait after it
        # is a visible response. Do not count changes from later input.
        times=[t for t,phase,_,_ in inputs if phase == steps]
        lag=[next((p-t for p in changed if t <= p < min(n,t+300)),None) for t,n in zip(times,times[1:]+[times[-1]+300])]
        samples=[v for v in lag if v is not None]
        result[inside]={"changes":len(updates),"gap_median_ms":percentile(gaps,.5),"gap_p95_ms":percentile(gaps,.95),
                        "gap_max_ms":round(max(gaps),2),"gap_p99_ms":percentile(gaps,.99),"gaps_above_1_5_ticks_at_160hz":sum(t>9.375 for t in gaps),"gaps_over_25ms":sum(t>25 for t in gaps),
                        "step_responses":len(samples),"step_inputs":len(lag),"step_median_ms":percentile(samples,.5),"step_max_ms":round(max(samples),2) if samples else None,
                        "max_accumulated_compositor_frames":max((a for t,_,a in presents if start <= t <= stop),default=0)}
    return result


if __name__ == "__main__":
    print(json.dumps([summarize(Path(p)) for p in sys.argv[1:]], ensure_ascii=False, indent=2))
