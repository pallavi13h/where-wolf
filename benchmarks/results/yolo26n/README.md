# YOLO26n Edge Inference Evaluation

## Experimental Configurations

| Experiment | Implementation | Dataset |
|---|---|---|
| E4 | Python and Native NCNN | COCO128 |
| E5 | Rust and Native NCNN | COCO128 |
| E7 | Rust and Native NCNN | Where-Wolf V3 |

E6 is excluded because no finalized hardware benchmark
was retained.

## Numerical Results

| Metric | E4 | E5 | E7 |
|---|---:|---:|---:|
| Docker disk usage (MB) | 846.000 | 209.000 | 209.000 |
| Docker content size (MB) | 216.000 | 54.600 | 54.600 |
| Host CPU (%) | 26.571 | 24.334 | 23.571 |
| Container CPU (%) | 91.254 | 83.914 | 80.624 |
| Normalized container CPU (%) | 22.813 | 20.979 | 20.156 |
| Host RAM (MiB) | 674.989 | 633.364 | 623.299 |
| Container working-set RAM (MiB) | 113.151 | 58.718 | 46.911 |
| CPU variability (percentage points) | 16.863 | 2.253 | 2.413 |
| Average temperature (C) | 52.927 | 53.605 | 53.540 |
| Temperature increase (C) | 10.230 | 7.300 | 5.840 |
| Inference latency (ms) | 126.200 | 112.758 | 108.147 |
| Service latency (ms) | 138.301 | 144.539 | 137.437 |
| HTTP latency (ms) | 147.246 | 147.622 | 140.509 |
| Camera latency (ms) | 164.332 | 164.717 | 156.887 |
| P99 camera latency (ms) | 505.384 | 236.847 | 223.750 |
| Maximum camera latency (ms) | 568.297 | 311.875 | 323.973 |

## Comparative Visualizations

### Deployment Footprint

![Docker Footprint](graphs/docker_footprint.png)

![Docker Content Size](graphs/docker_content_size.png)

### Memory Utilization

![Average Container Ram](graphs/average_container_ram.png)

![Container Ram Over Time](graphs/container_ram_over_time.png)

![Host Ram Over Time](graphs/host_ram_over_time.png)

### CPU Utilization and Stability

![Average Host Cpu](graphs/average_host_cpu.png)

![Host Cpu Over Time](graphs/host_cpu_over_time.png)

![Container Cpu Over Time](graphs/container_cpu_over_time.png)

![Cpu Variability](graphs/cpu_variability.png)

### Thermal Performance

![Temperature Over Time](graphs/temperature_over_time.png)

![Temperature Increase](graphs/temperature_increase.png)

### Inference Performance

![Average Inference Latency](graphs/average_inference_latency.png)

![Average Camera Latency](graphs/average_camera_latency.png)

![P99 Camera Latency](graphs/p99_camera_latency.png)

![Camera Latency Distribution](graphs/camera_latency_distribution.png)


## E5 versus E7

| Metric | E5 | E7 | Reduction (%) |
|---|---:|---:|---:|
| Docker disk usage (MB) | 209.000 | 209.000 | 0.00 |
| Docker content size (MB) | 54.600 | 54.600 | 0.00 |
| Host CPU (%) | 24.334 | 23.571 | 3.14 |
| Container CPU (%) | 83.914 | 80.624 | 3.92 |
| Normalized container CPU (%) | 20.979 | 20.156 | 3.92 |
| Host RAM (MiB) | 633.364 | 623.299 | 1.59 |
| Container working-set RAM (MiB) | 58.718 | 46.911 | 20.11 |
| CPU variability (percentage points) | 2.253 | 2.413 | -7.10 |
| Average temperature (C) | 53.605 | 53.540 | 0.12 |
| Temperature increase (C) | 7.300 | 5.840 | 20.00 |
| Inference latency (ms) | 112.758 | 108.147 | 4.09 |
| Service latency (ms) | 144.539 | 137.437 | 4.91 |
| HTTP latency (ms) | 147.622 | 140.509 | 4.82 |
| Camera latency (ms) | 164.717 | 156.887 | 4.75 |
| P99 camera latency (ms) | 236.847 | 223.750 | 5.53 |
| Maximum camera latency (ms) | 311.875 | 323.973 | -3.88 |


## Threats to Validity

- Only one completed benchmark per configuration was evaluated.
- Starting temperatures and live camera inputs varied between runs.
- E5 used a confidence threshold of 0.40, whereas E7 used 0.25.
- E7 changes model weights, training dataset and class count together.
- Observed differences cannot be attributed exclusively to dataset
  specialization.
- E7 recorded historical throttling flags of 0x50000, indicating
  previous undervoltage and throttling events. Active throttling
  was not indicated at the recorded samples.
- The Raspberry Pi clock was incorrect during the E7 experiment.
  Relative elapsed-time measurements are used for analysis.
- Docker footprint values are rounded measurements reported by
  Docker Desktop for the deployment images.
- CPU utilization and temperature are not direct measurements
  of electrical power or energy consumption.
- A fixed two-FPS workload does not establish maximum throughput.
- Successful inference requests do not establish model accuracy.
- V3 is a controlled demonstration model that has not satisfied
  all original production accuracy acceptance criteria.

Positive reduction percentages indicate lower observed values.
Negative percentages indicate an increase. Percentage changes
in temperature are descriptive rather than efficiency measures.


## Raw Benchmark Results

- [E4 benchmark](e4/)
- [E5 benchmark](e5/)
- [E7 benchmark](e7/)
- [Comparison CSV](comparison.csv)
- [Consolidated research](../all/README.md)

## Reproducibility

```bash
python benchmarks/scripts/generate_comparison.py --group yolo26n
python benchmarks/scripts/generate_graphs.py --group yolo26n
```

