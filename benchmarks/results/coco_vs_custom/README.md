# COCO128 versus Where-Wolf V3

## Research Objective

Compare the general-purpose COCO128-based YOLO26n reference
model with the specialized Where-Wolf V3 detector using
the same Rust NCNN deployment architecture.

## Experimental Configuration

| Parameter | E5 | E7 |
|---|---|---|
| Model | YOLO26n | YOLO26n V3 |
| Dataset | COCO128 | Where-Wolf V3 |
| Classes | 80 | 3 |
| Backend | Rust NCNN | Rust NCNN |
| Input resolution | 320 x 320 | 320 x 320 |
| Output dimensions | 84 x 2100 | 7 x 2100 |
| Confidence threshold | 0.40 | 0.25 |
| NMS IoU | 0.45 | 0.45 |
| Hardware | Raspberry Pi 4 | Raspberry Pi 4 |
| Benchmark duration | 600 seconds | 600 seconds |
| Target FPS | 2 | 2 |

## Performance Comparison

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

## Output Tensor Size

| Metric | E5 | E7 |
|---|---:|---:|
| FP32 output values | 176400 | 14700 |
| Raw output bytes | 705600 | 58800 |
| Raw output size (KiB) | 689.06 | 57.42 |

The theoretical reduction in raw output tensor size is 91.67
percent.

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


## Conclusion

The comparison quantifies the observed runtime impact of
deploying the specialized V3 model under a fixed camera workload.

It does not isolate dataset effects from changes in model
weights, class count, confidence threshold or camera inputs.

## Reproducibility

```bash
python benchmarks/scripts/generate_comparison.py --group coco_vs_custom
python benchmarks/scripts/generate_graphs.py --group coco_vs_custom
```


[Full consolidated evaluation](../all/README.md)
