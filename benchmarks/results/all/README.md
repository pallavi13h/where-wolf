# Where-Wolf: Edge AI Architecture Evaluation

## 1. Research Objective

Where-Wolf investigates resource-efficient object detection
architectures for wildlife monitoring on edge hardware.

The experimental work evaluates framework overhead, programming
language, model architecture and specialized model deployment
on the Raspberry Pi 4.

## 2. Research Questions

- How does removing high-level inference frameworks affect
  deployment footprint and resource consumption?
- How does native Rust NCNN compare with Python NCNN?
- How do YOLO11n and YOLO26n compare under similar workloads?
- How does a specialized wildlife detector compare with the
  COCO128-based YOLO26n reference implementation?

## 3. Experimental Architectures

| Experiment | Model | Language | Backend | Dataset |
|---|---|---|---|---|
| E1 | YOLO11n | Python | Ultralytics NCNN | COCO128 |
| E2 | YOLO11n | Python | Native NCNN | COCO128 |
| E3 | YOLO11n | Rust | Native NCNN | COCO128 |
| E4 | YOLO26n | Python | Native NCNN | COCO128 |
| E5 | YOLO26n | Rust | Native NCNN | COCO128 |
| E6 | YOLO26n V2 | Rust | Native NCNN | Custom V2 |
| E7 | YOLO26n V3 | Rust | Native NCNN | Custom V3 |

E6 was an intermediate model development experiment.
It is excluded from numerical comparisons because no finalized
hardware benchmark was retained.

## 4. Hardware and Methodology

- Raspberry Pi 4 Model B with 8 GB RAM.
- ARM64 Docker containers.
- 600-second target duration per experiment.
- Target inference frequency of two requests per second.
- Resource monitoring every five seconds.
- Camera resolution of 800 x 600.
- Model input resolution of 320 x 320.

The original E1-E5 evaluation used models trained on COCO128
for 20 epochs. E7 uses the specialized Where-Wolf V3 model.

| Aggregate measurement | Result |
|---|---:|
| Completed benchmark experiments | 6 |
| Total measured duration (minutes) | 60.00 |
| Successful inference requests | 7,200 |
| Failed requests | 0 |
| Missed requests | 0 |
| Resource samples | 720 |

## 5. Consolidated Results

| Metric | E1 | E2 | E3 | E4 | E5 | E7 |
|---|---:|---:|---:|---:|---:|---:|
| Docker disk usage (MB) | 2400.000 | 848.000 | 210.000 | 846.000 | 209.000 | 209.000 |
| Docker content size (MB) | 549.000 | 217.000 | 55.400 | 216.000 | 54.600 | 54.600 |
| Host CPU (%) | 27.688 | 27.402 | 25.980 | 26.571 | 24.334 | 23.571 |
| Container CPU (%) | 96.170 | 94.460 | 89.451 | 91.254 | 83.914 | 80.624 |
| Normalized container CPU (%) | 24.043 | 23.615 | 22.363 | 22.813 | 20.979 | 20.156 |
| Host RAM (MiB) | 881.433 | 667.210 | 622.539 | 674.989 | 633.364 | 623.299 |
| Container working-set RAM (MiB) | 318.260 | 172.245 | 54.376 | 113.151 | 58.718 | 46.911 |
| CPU variability (percentage points) | 16.228 | 14.869 | 2.205 | 16.863 | 2.253 | 2.413 |
| Average temperature (C) | 53.848 | 53.142 | 53.207 | 52.927 | 53.605 | 53.540 |
| Temperature increase (C) | 9.250 | 8.280 | 7.790 | 10.230 | 7.300 | 5.840 |
| Inference latency (ms) | 130.577 | 129.708 | 120.524 | 126.200 | 112.758 | 108.147 |
| Service latency (ms) | 145.452 | 140.690 | 151.760 | 138.301 | 144.539 | 137.437 |
| HTTP latency (ms) | 153.462 | 149.014 | 154.779 | 147.246 | 147.622 | 140.509 |
| Camera latency (ms) | 170.080 | 165.559 | 171.646 | 164.332 | 164.717 | 156.887 |
| P99 camera latency (ms) | 468.900 | 458.872 | 242.107 | 505.384 | 236.847 | 223.750 |
| Maximum camera latency (ms) | 478.968 | 508.831 | 337.403 | 568.297 | 311.875 | 323.973 |

Unless otherwise specified, resource and latency measurements
represent arithmetic means.

Container CPU follows the per-core convention, while normalized
CPU expresses usage relative to aggregate four-core capacity.

## 6. Comparative Visualizations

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


## 7. Research Findings

### E1 vs E2: Framework Dependency Reduction

Replacing Ultralytics with direct Python NCNN reduced
deployment footprint and container memory consumption.

### E2 vs E3: Native Rust Implementation

The Rust implementation reduced deployment overhead and
demonstrated improved latency predictability.

### E2 vs E4: Model Architecture

The comparison evaluates YOLO11n and YOLO26n within
the Python NCNN implementation.

### E4 vs E5: YOLO26n Runtime Optimization

Rust-based YOLO26n demonstrated lower observed CPU and
memory consumption and improved tail latency.

### E3 vs E5: Original Architecture Selection

E5 was selected as the preferred general-purpose architecture
based on its balance of resource consumption and latency.

### E5 vs E7: Specialized Wildlife Detection

E7 preserves the Rust NCNN inference architecture while
replacing the reference model with a specialized detector
for Wolf, Dog and Fox.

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

The output tensor decreases from 84 x 2100 to 7 x 2100 FP32
values, representing a theoretical 91.67 percent reduction
in raw output tensor size.

This does not imply an equivalent reduction in overall
inference memory or latency.

## 8. Improvement Over Original Baseline

| Metric | E1 | E7 | Reduction (%) |
|---|---:|---:|---:|
| Docker disk usage (MB) | 2400.000 | 209.000 | 91.29 |
| Docker content size (MB) | 549.000 | 54.600 | 90.05 |
| Host CPU (%) | 27.688 | 23.571 | 14.87 |
| Container CPU (%) | 96.170 | 80.624 | 16.17 |
| Normalized container CPU (%) | 24.043 | 20.156 | 16.17 |
| Host RAM (MiB) | 881.433 | 623.299 | 29.29 |
| Container working-set RAM (MiB) | 318.260 | 46.911 | 85.26 |
| CPU variability (percentage points) | 16.228 | 2.413 | 85.13 |
| Average temperature (C) | 53.848 | 53.540 | 0.57 |
| Temperature increase (C) | 9.250 | 5.840 | 36.86 |
| Inference latency (ms) | 130.577 | 108.147 | 17.18 |
| Service latency (ms) | 145.452 | 137.437 | 5.51 |
| HTTP latency (ms) | 153.462 | 140.509 | 8.44 |
| Camera latency (ms) | 170.080 | 156.887 | 7.76 |
| P99 camera latency (ms) | 468.900 | 223.750 | 52.28 |
| Maximum camera latency (ms) | 478.968 | 323.973 | 32.36 |

## 9. Selected Deployment Configuration

E7 is selected for the controlled Where-Wolf demonstration.

| Component | Technology |
|---|---|
| Object detection | YOLO26n V3 |
| Classes | Wolf, Dog, Fox |
| Inference engine | Native NCNN |
| Programming language | Rust |
| Native interface | C API / FFI |
| HTTP framework | Axum |
| Async runtime | Tokio |
| Deployment | ARM64 Docker |
| Hardware | Raspberry Pi 4 |
| Confidence threshold | 0.25 |
| NMS IoU | 0.45 |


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


## Additional Research Reports

- [Original E1-E5 evaluation](README_E1_E5.md)
- [YOLO11n experiments](../yolo11n/README.md)
- [YOLO26n experiments](../yolo26n/README.md)
- [COCO128 versus custom V3](../coco_vs_custom/README.md)
- [Consolidated numerical results](comparison.csv)

## Reproducibility

```bash
python benchmarks/scripts/generate_comparison.py --group all
python benchmarks/scripts/generate_graphs.py --group all
```


## Future Work

- Real-time observability dashboard.
- Telegram notifications.
- Acoustic alert integration.
- Temporal confirmation and alert cooldown.
- Integrated system benchmarking.
- Independent outdoor wildlife validation.

## Conclusion

The experiments establish a resource-efficient deployment
architecture for controlled wildlife detection on Raspberry Pi.

Production readiness remains dependent on model accuracy,
environmental validation and integrated system evaluation.
