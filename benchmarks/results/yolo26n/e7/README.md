# E7 — Where-Wolf V3 Raspberry Pi benchmark

Native ARM64 Rust + NCNN inference, specialized YOLO26n (Wolf, Dog, Fox).
This folder preserves the supplied raw Pi data and reproducible plots.

## Workload and completion

600 seconds, target 2 FPS, 1,200 attempted and successful requests, zero failures or missed requests, 120 resource samples.
The recorded configuration from the project is 320×320 model input, 800×600 camera capture, confidence 0.25, IoU threshold 0.45.
E5 used COCO YOLO26n with confidence 0.40 and the same nominal workload.
The E7 filenames use the Pi's local clock (2026-12-02); the Pi clock was known to be incorrect. Original timestamps are preserved.

## E5 vs E7

E7 values are from the supplied summary and CSVs. E5 values are previously recorded project summary figures, not independently reverified against original E5 CSVs in this package. All values are means except the explicitly labelled P99. Reductions are relative to E5.

| Metric | E5 COCO | E7 V3 | Reduction |
|---|---:|---:|---:|
| Container RAM (MiB) | 58.718 | 46.911 | 20.11% |
| Container CPU (%) | 83.914 | 80.624 | 3.92% |
| Normalized container CPU (%) | 20.979 | 20.156 | 3.92% |
| Host CPU (%) | 24.334 | 23.571 | 3.14% |
| Host RAM (MiB) | 633.364 | 623.299 | 1.59% |
| Inference latency (ms) | 112.758 | 108.147 | 4.09% |
| Service latency (ms) | 144.539 | 137.437 | 4.91% |
| HTTP latency (ms) | 147.622 | 140.509 | 4.82% |
| Camera pipeline latency (ms) | 164.717 | 156.887 | 4.75% |
| Camera pipeline P99 (ms) | 236.847 | 223.750 | 5.53% |

## Comparison plots

![CPU comparison](plots/e5_vs_e7_cpu.png)

![Memory comparison](plots/e5_vs_e7_memory.png)

![Latency comparison](plots/e5_vs_e7_latency.png)

![Relative reductions](plots/e5_vs_e7_reductions.png)

## E7 time series and distributions

<details><summary>Camera pipeline ms</summary>

![camera_pipeline_ms](plots/camera_pipeline_ms.png)

</details>

<details><summary>Camera pipeline ms histogram</summary>

![camera_pipeline_ms_histogram](plots/camera_pipeline_ms_histogram.png)

</details>

<details><summary>Container cpu normalized percent</summary>

![container_cpu_normalized_percent](plots/container_cpu_normalized_percent.png)

</details>

<details><summary>Container cpu percent</summary>

![container_cpu_percent](plots/container_cpu_percent.png)

</details>

<details><summary>Container ram mib</summary>

![container_ram_mib](plots/container_ram_mib.png)

</details>

<details><summary>Cpu frequency mhz</summary>

![cpu_frequency_mhz](plots/cpu_frequency_mhz.png)

</details>

<details><summary>Host cpu percent</summary>

![host_cpu_percent](plots/host_cpu_percent.png)

</details>

<details><summary>Host ram mib</summary>

![host_ram_mib](plots/host_ram_mib.png)

</details>

<details><summary>Host ram percent</summary>

![host_ram_percent](plots/host_ram_percent.png)

</details>

<details><summary>Http latency ms</summary>

![http_latency_ms](plots/http_latency_ms.png)

</details>

<details><summary>Http latency ms histogram</summary>

![http_latency_ms_histogram](plots/http_latency_ms_histogram.png)

</details>

<details><summary>Inference ms</summary>

![inference_ms](plots/inference_ms.png)

</details>

<details><summary>Inference ms histogram</summary>

![inference_ms_histogram](plots/inference_ms_histogram.png)

</details>

<details><summary>Latency boxplot</summary>

![latency_boxplot](plots/latency_boxplot.png)

</details>

<details><summary>Latency ecdf</summary>

![latency_ecdf](plots/latency_ecdf.png)

</details>

<details><summary>Latency percentiles</summary>

![latency_percentiles](plots/latency_percentiles.png)

</details>

<details><summary>Request completion</summary>

![request_completion](plots/request_completion.png)

</details>

<details><summary>Service latency ms</summary>

![service_latency_ms](plots/service_latency_ms.png)

</details>

<details><summary>Service latency ms histogram</summary>

![service_latency_ms_histogram](plots/service_latency_ms_histogram.png)

</details>

<details><summary>Temperature c</summary>

![temperature_c](plots/temperature_c.png)

</details>

<details><summary>Throughput</summary>

![throughput](plots/throughput.png)

</details>

## Thermal and validity notes

Starting temperature 49.173 °C; final 55.017 °C; maximum sampled 56.478 °C.
All 120 throttling samples and both endpoint flags were `0x50000`: historical undervoltage and throttling flags set, no current throttling bits set at the recorded samples. This does not exclude transient events between samples or establish when the historical events occurred. E5 had previously reported `0x0`; this is a comparability limitation.

The comparison uses one run per configuration, live camera inputs were not identical, confidence thresholds and model weights differ, and no maximum-throughput or power test was performed. Results are descriptive, not proof of causal improvement or statistical significance. No E7 Docker image size was supplied; the TAR size is not a substitute. Raw output tensor size is theoretically 57.42 KiB (7×2100 FP32) vs 689.06 KiB (84×2100 FP32) for E5, a 91.67% reduction. This is not total model memory. Request success does not measure detection accuracy. V3 is a demonstration model, not validated for autonomous safety alerts.

## Reproduce plots

```bash
python -m pip install pandas numpy matplotlib
python generate_plots.py
```

Original raw files are in `raw/`; `e5_vs_e7.csv` contains the comparison inputs. The plots use a new standalone generator; the historical plotting implementation was not available for inspection.
