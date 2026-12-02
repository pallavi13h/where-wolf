# Where-Wolf | YOLO11n Experimental Evaluation

## 1. Overview

Where-Wolf is a resource-efficient edge AI system designed for wildlife detection using Raspberry Pi hardware.

This experimental phase evaluates three different software architectures for deploying the same YOLO11n object detection model.

The primary objectives are:

- Minimize deployment footprint.
- Reduce memory consumption.
- Reduce CPU utilization.
- Minimize thermal overhead.
- Maintain reliable real-time object detection.
- Improve inference latency stability.

## 2. Experimental Architectures

| Experiment | Language | Inference Architecture | HTTP Framework |
|---|---|---|---|
| E1 | Python | Ultralytics + NCNN | FastAPI |
| E2 | Python | Direct NCNN | FastAPI |
| E3 | Rust | Direct NCNN through FFI | Axum |

### E1 — Baseline Implementation

The baseline implementation uses the Ultralytics framework for image preprocessing, neural network inference and post-processing.

Dependencies include Python, PyTorch, Ultralytics, OpenCV, NumPy and NCNN.

### E2 — Lightweight Python Implementation

E2 eliminates PyTorch and Ultralytics from the inference service.

Image preprocessing and post-processing are implemented explicitly using OpenCV and NumPy. Neural network execution is performed directly through the NCNN Python bindings.

### E3 — Native Rust Implementation

E3 replaces the Python inference service with a native Rust application.

The implementation includes:

- Rust Foreign Function Interface (FFI) bindings for NCNN.
- Native image preprocessing using the Rust image crate.
- Custom confidence filtering and Non-Maximum Suppression.
- Automatic management of native NCNN resources.
- Dedicated inference worker thread.
- Bounded inference request queue.
- Axum HTTP server.
- Operational metrics and health monitoring.
- Multi-stage ARM64 Docker build.

The production container does not require Python, PyTorch, Ultralytics or OpenCV.

## 3. Experimental Environment

| Parameter | Configuration |
|---|---|
| Hardware | Raspberry Pi 4 Model B |
| RAM | 8 GB |
| Operating System | Raspberry Pi OS / Debian Trixie |
| CPU Architecture | ARM64 |
| CPU Cores | 4 |
| Camera Sensor | Sony IMX219 |
| Camera Resolution | 800 × 600 |
| Object Detection Model | YOLO11n |
| Model Input Resolution | 320 × 320 |
| Confidence Threshold | 0.40 |
| NMS IoU Threshold | 0.45 |
| Inference Engine | NCNN |
| Deployment | Docker |
| Workload | Real-time camera detection |
| Target Frame Rate | 2 FPS |
| Benchmark Duration | 600 seconds |
| Resource Sampling Interval | 5 seconds |
| Warm-up Requests | 5 |
| Thermal Safety Cutoff | 80°C |

## 4. Benchmarking Methodology

Each implementation was executed independently on the same Raspberry Pi.

Only one detection container was active during each experiment.

The shared benchmarking application performed the following operations:

1. Capture a live camera frame.
2. Encode the frame as a JPEG image.
3. Submit the image to the detection service.
4. Receive the object detection response.
5. Draw bounding boxes and confidence scores.
6. Publish the annotated frame through an MJPEG stream.
7. Record request latency and resource utilization.
8. Repeat at a target rate of two frames per second.

The Raspberry Pi was allowed to cool down between experiments.

### Benchmark Architecture

```mermaid
flowchart TD
    A[Raspberry Pi Camera] --> B[Benchmark Application]
    B --> C[JPEG Encoding]
    C --> D[HTTP Detection Service]
    D --> E[Image Preprocessing]
    E --> F[NCNN Inference]
    F --> G[Post-processing]
    G --> H[JSON Prediction Response]
    H --> I[Bounding Box Visualization]
    I --> J[Live Browser Stream]
    B --> K[Request Metrics CSV]
    L[System Resource Monitor] --> M[Resource Metrics CSV]
    K --> N[Statistical Summary]
    M --> N
```

### Measurement Sources

| Metric | Measurement Source |
|---|---|
| Host CPU | /proc/stat |
| Host RAM | /proc/meminfo |
| Container CPU | cgroup v2 cpu.stat |
| Container Memory | cgroup v2 memory.current |
| CPU Temperature | Linux thermal sensor |
| CPU Frequency | Linux cpufreq |
| Thermal Throttling | vcgencmd |
| Inference Latency | Detection API |
| HTTP Latency | Benchmark application |
| Camera Pipeline Latency | Benchmark application |

Container working-set memory is calculated by subtracting inactive file cache from total cgroup memory usage.

Container CPU utilization is also normalized against the four available CPU cores.

## 5. Experimental Results

| Metric | E1 | E2 | E3 |
|---|---:|---:|---:|
| Docker Disk Usage | 2400 MB | 848 MB | **210 MB** |
| Docker Content Size | 549 MB | 217 MB | **55.4 MB** |
| Benchmark Duration | 600 s | 600 s | 600.01 s |
| Successful Requests | 1200 | 1200 | 1200 |
| Failed Requests | 0 | 0 | 0 |
| Missed Requests | 0 | 0 | 0 |
| Actual FPS | 2.00 | 2.00 | 2.00 |
| Average Host CPU | 27.69% | 27.40% | **25.98%** |
| Average Container CPU | 96.17% | 94.46% | **89.45%** |
| Peak Container CPU | 141.29% | 135.52% | **97.15%** |
| Normalized Container CPU | 24.04% | 23.62% | **22.36%** |
| Average Host RAM | 881.43 MiB | 667.21 MiB | **622.54 MiB** |
| Average Container RAM | 318.26 MiB | 172.25 MiB | **54.38 MiB** |
| Peak Container RAM | 329.69 MiB | 184.62 MiB | **54.82 MiB** |
| Starting Temperature | 47.225°C | 47.225°C | 46.738°C |
| Average Temperature | 53.848°C | **53.142°C** | 53.207°C |
| Maximum Temperature | 56.965°C | 56.965°C | **55.991°C** |
| Temperature Increase | 9.25°C | 8.28°C | **7.79°C** |
| Average Inference Latency | 130.58 ms | 129.71 ms | **120.52 ms** |
| Average Service Latency | 145.45 ms | **140.69 ms** | 151.76 ms |
| Average HTTP Latency | 153.46 ms | **149.01 ms** | 154.78 ms |
| Average Camera Pipeline Latency | 170.08 ms | **165.56 ms** | 171.65 ms |
| P95 Camera Pipeline Latency | 222.38 ms | **213.60 ms** | 215.34 ms |
| P99 Camera Pipeline Latency | 468.90 ms | 458.87 ms | **242.11 ms** |
| Maximum Camera Pipeline Latency | 478.97 ms | 508.83 ms | **337.40 ms** |
| Thermal Throttling | None | None | None |

Bold values indicate the best observed result for the respective metric. Resource peaks are sampled maxima.

## 6. Deployment Footprint

![Docker Footprint](graphs/docker_footprint.png)

![Docker Content Size](graphs/docker_content_size.png)

The Rust implementation reduced the Docker disk footprint from approximately 2.4 GB to 210 MB.

This represents:

- 91.25% reduction compared with E1.
- 75.24% reduction compared with E2.

Docker disk usage and Docker content size are distinct measurements.

## 7. Memory Efficiency

![Average Container RAM](graphs/average_container_ram.png)

![Container RAM Over Time](graphs/container_ram_over_time.png)

![Host RAM Over Time](graphs/host_ram_over_time.png)

E3 achieved an average container working-set memory consumption of approximately 54.38 MiB.

Compared with E1, this represents an approximately 82.91% reduction.

Compared with E2, this represents an approximately 68.43% reduction.

The results demonstrate the substantial memory savings associated with removing heavyweight framework dependencies and the Python runtime from the detection container.

## 8. CPU Efficiency

![Average Host CPU](graphs/average_host_cpu.png)

![Host CPU Over Time](graphs/host_cpu_over_time.png)

![Container CPU Over Time](graphs/container_cpu_over_time.png)

![CPU Variability](graphs/cpu_variability.png)

E3 recorded the lowest average host and container CPU utilization.

The average container CPU utilization decreased from 96.17% in E1 to 89.45% in E3, representing a reduction of approximately 6.99%.

The improvement in average CPU consumption is smaller than the improvement in memory consumption.

This is consistent with the fact that all three implementations rely on NCNN for computationally intensive neural network operations.

E3 also recorded substantially lower CPU utilization variability.

| Experiment | Container CPU Standard Deviation |
|---|---:|
| E1 | 16.228 percentage points |
| E2 | 14.869 percentage points |
| E3 | 2.205 percentage points |

## 9. Thermal Performance

![Temperature Over Time](graphs/temperature_over_time.png)

![Temperature Increase](graphs/temperature_increase.png)

All three implementations completed their benchmarks without recorded thermal throttling.

E3 recorded the lowest maximum sampled temperature and temperature increase, while E2 achieved the lowest average temperature.

The thermal differences between E2 and E3 are relatively small.

Repeated experiments under controlled ambient temperatures are required before drawing definitive conclusions about thermal efficiency.

## 10. Inference and End-to-End Latency

![Average Inference Latency](graphs/average_inference_latency.png)

![Average Camera Pipeline Latency](graphs/average_camera_latency.png)

E3 achieved the lowest reported average inference latency.

However, E2 achieved the lowest average complete camera pipeline latency.

The following table presents an approximate breakdown of the average camera pipeline latency.

| Operation | E1 | E2 | E3 |
|---|---:|---:|---:|
| Reported Inference | 130.58 ms | 129.71 ms | 120.52 ms |
| Other Service Operations | 14.88 ms | 10.98 ms | 31.24 ms |
| HTTP Overhead | 8.01 ms | 8.32 ms | 3.02 ms |
| Camera Operations | 16.62 ms | 16.55 ms | 16.87 ms |

These values are derived from differences between the recorded average latency measurements.

The Rust image preprocessing pipeline represents a potential optimization opportunity. Additional instrumentation is required to isolate the exact source of service overhead.

## 11. Latency Stability

![P99 Camera Latency](graphs/p99_camera_latency.png)

![Camera Latency Distribution](graphs/camera_latency_distribution.png)

Latency stability represents one of the most significant performance advantages observed in E3.

| Metric | E1 | E2 | E3 |
|---|---:|---:|---:|
| Inference Standard Deviation | 52.23 ms | 50.11 ms | 14.63 ms |
| Camera Pipeline Standard Deviation | 54.24 ms | 51.88 ms | 19.65 ms |
| P99 Inference Latency | 426.19 ms | 414.47 ms | 165.11 ms |
| P99 Camera Pipeline Latency | 468.90 ms | 458.87 ms | 242.11 ms |

E3 reduced P99 camera pipeline latency by approximately 48.37% compared with E1.

This indicates more predictable execution under the tested workload, although it does not establish hard real-time guarantees.

## 12. Overall Experimental Findings

| Evaluation Category | Best Observed Implementation |
|---|---|
| Deployment Footprint | E3 |
| Memory Consumption | E3 |
| Average CPU Utilization | E3 |
| CPU Stability | E3 |
| Average Temperature | E2 |
| Maximum Temperature | E3 |
| Average Reported Inference Latency | E3 |
| Average Camera Pipeline Latency | E2 |
| Tail Latency | E3 |
| Latency Stability | E3 |
| Request Reliability | All Three |

The native Rust implementation provides the strongest overall combination of resource efficiency, deployment footprint and predictable execution under the tested workload.

## 13. Experimental Limitations

The following limitations must be considered when interpreting the results:

- Each implementation was evaluated in one 10-minute benchmark.
- Live camera inputs were not pixel-identical across experiments.
- NCNN thread counts were not explicitly standardized.
- E3 uses a different image decoding and resizing library.
- Starting CPU temperatures differed slightly.
- Ambient temperature was not independently recorded.
- Reported inference timing boundaries may differ between implementations.
- The fixed 2 FPS workload does not establish maximum achievable throughput.
- Electrical power consumption was not directly measured.
- Dataset-level detection accuracy has not yet been evaluated.
- Sampled resource peaks may not represent absolute maximum resource consumption.
- The current model uses COCO classes rather than a dedicated wolf detection dataset.

The experiments compare complete software architectures rather than isolating the programming language as the sole independent variable.

## 14. Repository Structure

```text
benchmarks/
├── scripts/
│   ├── benchmark.py
│   ├── live_camera.py
│   └── generate_graphs.py
└── results/
    └── yolo11n/
        ├── e1/
        ├── e2/
        ├── e3/
        ├── graphs/
        ├── comparison.csv
        └── README.md
```

Each experiment directory contains:

- Resource utilization CSV.
- Per-request latency CSV.
- Statistical summary JSON.

### Raw Experimental Data

- [Experiment E1](e1/)
- [Experiment E2](e2/)
- [Experiment E3](e3/)
- [Consolidated Comparison](comparison.csv)
- [Comparative Graphs](graphs/)

## 15. Reproducing the Graphs

From the repository root:

```bash
python -m pip install "matplotlib>=3.9,<4"
python benchmarks/scripts/generate_graphs.py
```

The script generates 15 comparative graphs using the original benchmark data and recorded Docker image sizes.

## 16. Conclusion

The experimental evaluation demonstrates that a native Rust-based object detection service can substantially reduce deployment footprint and memory requirements while maintaining the required real-time inference throughput.

Compared with the baseline implementation, E3 achieved:

- Approximately 91.25% reduction in Docker disk footprint.
- Approximately 82.91% reduction in container memory consumption.
- Approximately 6.99% reduction in average container CPU utilization.
- Approximately 48.37% reduction in P99 camera pipeline latency.
- Zero failed or missed inference requests.

Based on the current experimental evidence, E3 is the preferred YOLO11n deployment architecture for Where-Wolf.

Further evaluation is required before selecting the final production architecture.

## 17. Future Work

- Evaluate YOLO26n using the same three deployment architectures.
- Compare YOLO11n and YOLO26n.
- Conduct repeated benchmark trials.
- Evaluate maximum inference throughput.
- Measure electrical power consumption and energy per inference.
- Optimize Rust image preprocessing.
- Train and evaluate a wolf-specific detection model.
- Integrate the selected architecture with the observability dashboard.
- Conduct long-duration field deployment experiments.
