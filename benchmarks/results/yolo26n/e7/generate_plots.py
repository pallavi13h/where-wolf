"""Generate E7 plots from original CSVs, and comparison from recorded E5 summary figures."""
from pathlib import Path
import json
import pandas as pd
import numpy as np
import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt

ROOT = Path(__file__).resolve().parent
RAW = ROOT / "raw"
PLOTS = ROOT / "plots"
PLOTS.mkdir(exist_ok=True)
r = pd.read_csv(next(RAW.glob("E7_*_requests.csv")))
s = pd.read_csv(next(RAW.glob("E7_*_resources.csv")))
summary = json.loads(next(RAW.glob("E7_*_summary.json")).read_text())
comparison = pd.read_csv(ROOT / "e5_vs_e7.csv")
assert len(r) == 1200 and r.success.eq(1).all() and r.request_slot.nunique() == 1200
assert len(s) == 120
labels = {'container_ram_mib': 'Container RAM (MiB)', 'container_cpu_percent': 'Container CPU (%)', 'container_cpu_normalized_percent': 'Normalized container CPU (%)', 'host_cpu_percent': 'Host CPU (%)', 'host_ram_mib': 'Host RAM (MiB)', 'inference_ms': 'Inference latency (ms)', 'service_latency_ms': 'Service latency (ms)', 'http_latency_ms': 'HTTP latency (ms)', 'camera_pipeline_ms': 'Camera pipeline latency (ms)', 'temperature_c': 'CPU temperature (°C)', 'cpu_frequency_mhz': 'CPU frequency (MHz)', 'host_ram_percent': 'Host RAM (%)'}
def finish(fig, ax, name):
    ax.grid(alpha=.22)
    fig.tight_layout()
    fig.savefig(PLOTS / (name + ".png"), dpi=160, bbox_inches="tight")
    plt.close(fig)
for key in ["container_cpu_percent","container_cpu_normalized_percent","host_cpu_percent","container_ram_mib","host_ram_mib","host_ram_percent","temperature_c","cpu_frequency_mhz"]:
    fig,ax=plt.subplots(figsize=(8,4))
    ax.plot(s.elapsed_seconds,s[key],linewidth=1.3,label="E7")
    ax.axhline(s[key].mean(),linestyle="--",label="Mean")
    ax.set(title="E7 | "+labels[key],xlabel="Elapsed time (s)",ylabel=labels[key])
    ax.legend()
    finish(fig,ax,key)
latencies=["inference_ms","service_latency_ms","http_latency_ms","camera_pipeline_ms"]
for key in latencies:
    fig,ax=plt.subplots(figsize=(8,4))
    ax.plot(r.elapsed_seconds,r[key],alpha=.6,linewidth=.65,label="Per request")
    ax.axhline(r[key].mean(),linestyle="--",label="Mean")
    ax.set(title="E7 | "+labels[key],xlabel="Elapsed time (s)",ylabel=labels[key])
    ax.legend()
    finish(fig,ax,key)
    fig,ax=plt.subplots(figsize=(8,4))
    ax.hist(r[key],bins=35)
    ax.set(title="E7 | "+labels[key]+" distribution",xlabel=labels[key],ylabel="Requests")
    finish(fig,ax,key+"_histogram")
fig,ax=plt.subplots(figsize=(8,4))
for key in latencies:
    values=np.sort(r[key])
    ax.plot(values,np.arange(1,len(values)+1)/len(values),label=labels[key])
ax.set(title="E7 | Empirical latency CDF",xlabel="Latency (ms)",ylabel="Cumulative fraction")
ax.legend(fontsize=8)
finish(fig,ax,"latency_ecdf")
fig,ax=plt.subplots(figsize=(8,4))
ax.boxplot([r[k] for k in latencies],labels=["Inference","Service","HTTP","Camera"])
ax.set(title="E7 | Latency distribution",ylabel="Latency (ms)")
finish(fig,ax,"latency_boxplot")
fig,ax=plt.subplots(figsize=(8,4))
x=np.arange(4)
for i,stat in enumerate(["median","p95","p99"]):
    ax.bar(x+(i-1)*.25,[summary[k][stat] for k in latencies],width=.25,label=stat)
ax.set_xticks(x,["Inference","Service","HTTP","Camera"])
ax.set(title="E7 | Latency percentiles",ylabel="Latency (ms)")
ax.legend()
finish(fig,ax,"latency_percentiles")
fig,ax=plt.subplots(figsize=(8,4))
ax.bar(["Successful","Failed","Missed"],[summary["successful_requests"],summary["failed_requests"],summary["missed_requests"]])
ax.set(title="E7 | Request completion",ylabel="Requests")
finish(fig,ax,"request_completion")
fig,ax=plt.subplots(figsize=(8,4))
ax.plot(r.elapsed_seconds,np.arange(1,len(r)+1),label="Completed")
ax.plot([0,600],[0,1200],linestyle="--",label="Target")
ax.set(title="E7 | Cumulative request completion",xlabel="Elapsed time (s)",ylabel="Requests")
ax.legend()
finish(fig,ax,"throughput")
for group, name in [
    (["container_cpu_percent","container_cpu_normalized_percent","host_cpu_percent"],"cpu"),
    (["container_ram_mib","host_ram_mib"],"memory"),
    (latencies+["camera_pipeline_p99_ms"],"latency")]:
    d=comparison.set_index("metric").loc[group]
    fig,ax=plt.subplots(figsize=(9,4.8))
    x=np.arange(len(d))
    ax.bar(x-.18,d.E5,width=.36,label="E5 COCO")
    ax.bar(x+.18,d.E7,width=.36,label="E7 V3")
    ax.set_xticks(x,[labels.get(k,"Camera P99 (ms)") for k in d.index],rotation=20,ha="right")
    ax.set(title="E5 vs E7 | "+name.capitalize()+" (recorded E5 baseline)")
    ax.legend()
    finish(fig,ax,"e5_vs_e7_"+name)
fig,ax=plt.subplots(figsize=(9,5.5))
d=comparison.sort_values("reduction_percent")
ax.barh([labels.get(k,"Camera P99 (ms)") for k in d.metric],d.reduction_percent)
ax.set(title="E5 to E7 | Observed relative reductions",xlabel="Reduction (%)")
finish(fig,ax,"e5_vs_e7_reductions")
