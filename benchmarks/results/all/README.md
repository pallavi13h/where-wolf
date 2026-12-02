# Where-Wolf: Edge AI Architecture Evaluation

## 1. Research Objective

Where-Wolf is an edge-based wildlife detection system designed to identify wolves in outdoor residential environments.

The objective of this experimental work is to evaluate lightweight object detection deployment architectures on a Raspberry Pi 4 and select an implementation that provides sufficient computational headroom for camera processing, observability and acoustic notification services.

## 2. Research Questions

- How does removing the high-level Ultralytics inference framework affect deployment footprint and resource consumption?
- How does a Rust-based native NCNN implementation compare with a Python-based implementation?
- How do YOLO11n and YOLO26n compare under similar edge inference workloads?
- Which complete deployment architecture provides the best overall balance of latency, resource utilization and operational stability?

## 3. Experimental Architectures

| Experiment | Model | Language | Backend |
|---|---|---|---|
| E1 | YOLO11n | Python | Ultralytics NCNN |
| E2 | YOLO11n | Python | Native NCNN |
| E3 | YOLO11n | Rust | Native NCNN |
| E4 | YOLO26n | Python | Native NCNN |
| E5 | YOLO26n | Rust | Native NCNN |

## 4. Hardware and Methodology

All five architectures were benchmarked on a Raspberry Pi 4 Model B with 8 GB RAM using ARM64 Docker containers.

Each experiment consisted of a 600-second live camera workload with a target inference frequency of two requests per second. Five warm-up requests preceded the measured workload, and hardware resource measurements were collected every five seconds.

The camera captured 800 × 600 images, while the detection models used a 320 × 320 input resolution.

Both model families were trained on COCO128 for 20 epochs for the purpose of architectural evaluation.

All five experiments completed successfully.

| Aggregate measurement | Result |
|---|---:|
| Completed experiments | 5 |
| Total measured duration | Approximately 50 minutes |
| Successful inference requests | 6,000 |
| Failed requests | 0 |
| Missed requests | 0 |
| Resource samples | 600 |
| Target FPS per experiment | 2 |
| Recorded throttling flags | None |

## 5. Consolidated Results

| Metric | E1 | E2 | E3 | E4 | E5 |
|---|---:|---:|---:|---:|---:|
| Docker disk usage (MB) | 2400 | 848 | 210 | 846 | 209 |
| Docker content size (MB) | 549 | 217 | 55.4 | 216 | 54.6 |
| Host CPU (%) | 27.688 | 27.402 | 25.980 | 26.571 | 24.334 |
| Container CPU (%) | 96.170 | 94.460 | 89.451 | 91.254 | 83.914 |
| Normalized container CPU (%) | 24.043 | 23.615 | 22.363 | 22.813 | 20.979 |
| Host RAM (MiB) | 881.433 | 667.210 | 622.539 | 674.989 | 633.364 |
| Container working-set RAM (MiB) | 318.260 | 172.245 | 54.376 | 113.151 | 58.718 |
| CPU utilization standard deviation | 16.228 | 14.869 | 2.205 | 16.863 | 2.253 |
| Average temperature (°C) | 53.848 | 53.142 | 53.207 | 52.927 | 53.605 |
| Temperature increase (°C) | 9.25 | 8.28 | 7.79 | 10.23 | 7.30 |
| Average inference latency (ms) | 130.577 | 129.708 | 120.524 | 126.200 | 112.758 |
| Average service latency (ms) | 145.452 | 140.690 | 151.760 | 138.301 | 144.539 |
| Average HTTP latency (ms) | 153.462 | 149.014 | 154.779 | 147.246 | 147.622 |
| Average camera latency (ms) | 170.080 | 165.559 | 171.646 | 164.332 | 164.717 |
| P99 camera latency (ms) | 468.900 | 458.872 | 242.107 | 505.384 | 236.847 |
| Maximum camera latency (ms) | 478.968 | 508.831 | 337.403 | 568.297 | 311.875 |

Unless otherwise specified, resource and latency measurements represent arithmetic means.

Container CPU percentages follow the per-core convention, while normalized container CPU percentages express usage relative to the aggregate four-core capacity. Memory measurements represent sampled working-set consumption. Docker disk footprint measurements are based on rounded Docker-reported values.

## 6. Comparative Visualizations

### Deployment Footprint

![Docker Footprint](graphs/docker_footprint.png)

![Docker Content Size](graphs/docker_content_size.png)

### Memory Utilization

![Average Container RAM](graphs/average_container_ram.png)

![Container RAM Over Time](graphs/container_ram_over_time.png)

![Host RAM Over Time](graphs/host_ram_over_time.png)

### CPU Utilization and Stability

![Average Host CPU](graphs/average_host_cpu.png)

![Host CPU Over Time](graphs/host_cpu_over_time.png)

![Container CPU Over Time](graphs/container_cpu_over_time.png)

![CPU Variability](graphs/cpu_variability.png)

### Thermal Performance

![CPU Temperature](graphs/temperature_over_time.png)

![Temperature Increase](graphs/temperature_increase.png)

### Inference Performance

![Average Inference Latency](graphs/average_inference_latency.png)

![Average Camera Latency](graphs/average_camera_latency.png)

![P99 Camera Latency](graphs/p99_camera_latency.png)

![Camera Latency Distribution](graphs/camera_latency_distribution.png)

## 7. Research Findings

### E1 vs E2: Framework Dependency Reduction

Replacing the high-level Ultralytics inference service with direct Python NCNN inference significantly reduced deployment footprint and container memory consumption while maintaining the target inference frequency.

### E2 vs E3: Native Rust Implementation

The Rust-based implementation demonstrated substantial reductions in memory consumption and deployment footprint. It also provided improved latency predictability and reduced CPU utilization variability.

### E2 vs E4: Model Architecture Comparison

Within the Python NCNN implementation, YOLO26n achieved lower observed container memory consumption and slightly lower average inference latency.

However, its P99 camera pipeline latency was higher than that of YOLO11n.

### E4 vs E5: YOLO26n Service Architecture

The Rust-based YOLO26n implementation demonstrated lower CPU utilization, smaller memory consumption and substantially improved tail latency relative to the Python implementation.

### E3 vs E5: Final Candidate Selection

E3 achieved the lowest container and host memory consumption.

E5 achieved lower average CPU utilization, reported inference latency, camera pipeline latency and P99 camera pipeline latency, at the cost of approximately 4.34 MiB of additional container working-set memory.

Given the available Raspberry Pi memory and the planned integration of additional services, this trade-off favors E5.

## 8. Selected Deployment Architecture

**E5 — YOLO26n + Rust + Native NCNN**

| Component | Selected Technology |
|---|---|
| Object detection | YOLO26n |
| Inference engine | Native NCNN |
| Programming language | Rust |
| Native interface | C API / FFI |
| HTTP framework | Axum |
| Async runtime | Tokio |
| Deployment | ARM64 Docker |
| Hardware | Raspberry Pi 4 |

Compared with the original E1 baseline, E5 demonstrated approximately:

- 91.29% lower Docker disk footprint.
- 81.55% lower container working-set memory.
- 12.74% lower average container CPU utilization.
- 13.65% lower reported inference latency.
- 49.49% lower P99 camera pipeline latency.

The selection prioritizes computational headroom and latency predictability rather than minimizing a single metric.

## 9. Threats to Validity

### Internal Validity

Only one completed benchmark was evaluated per architecture. Starting temperatures and live camera inputs varied between runs. Runtime builds, image processing implementations and inference measurement boundaries also differed.

Consequently, the observed differences cannot be attributed exclusively to model architecture or programming language.

### External Validity

Experiments were conducted on a single Raspberry Pi platform under a fixed two-FPS workload. Results do not establish maximum achievable throughput or performance under all operating conditions.

### Measurement Limitations

Resource measurements were sampled at five-second intervals. Reported resource peaks are sampled peaks rather than guaranteed instantaneous maxima.

CPU utilization and temperature are not direct measurements of electrical power or energy consumption.

### Model Accuracy Limitations

COCO128 was used for architectural evaluation and does not provide an independent assessment of wolf detection accuracy.

The final production model must be evaluated using a separate wildlife dataset with representative environmental conditions.

## 10. Future Work

The next development phase consists of:

1. Constructing a consolidated wildlife dataset.
2. Implementing a reproducible preprocessing and validation pipeline.
3. Training specialized detection models for wolves, dogs and foxes.
4. Evaluating wolf-specific precision, recall and false-positive rates.
5. Exporting the selected model to NCNN.
6. Integrating the model into the Rust inference service.
7. Developing the observability dashboard.
8. Integrating a speaker module with temporal confirmation and alert cooldown policies.
9. Benchmarking the fully integrated edge system.

## 11. Reproducibility

Generate consolidated graphs:

```bash
python benchmarks/scripts/generate_graphs.py --group all
```

Generate consolidated numerical results:

```bash
python benchmarks/scripts/generate_comparison.py --group all
```

Original benchmark measurements are preserved in the YOLO11n and YOLO26n result directories.

## 12. Conclusion

The experimental results support E5 as the preferred deployment architecture for the evaluated edge inference workload.

The architecture provides a strong foundation for resource-efficient wildlife monitoring on the Raspberry Pi. Final production readiness remains dependent on specialized model accuracy, integrated system performance and outdoor validation.