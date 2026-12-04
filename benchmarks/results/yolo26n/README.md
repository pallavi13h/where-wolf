# YOLO26n Edge Inference Benchmark

## Overview

This experiment evaluates two deployment architectures for YOLO26n on a Raspberry Pi 4. The objective is to identify a resource-efficient inference service capable of supporting real-time wildlife detection alongside additional edge services.

## Experimental Architectures

| Experiment | Model | Language | Inference Backend |
|---|---|---|---|
| E4 | YOLO26n | Python | Native NCNN |
| E5 | YOLO26n | Rust | Native NCNN |

Both architectures use identical trained NCNN model artifacts and a common HTTP API contract.

## Experimental Configuration

| Parameter | Configuration |
|---|---|
| Hardware | Raspberry Pi 4 Model B |
| Memory | 8 GB |
| Architecture | ARM64 |
| Deployment | Docker |
| Training dataset | COCO128 |
| Training epochs | 20 |
| Model input resolution | 320 × 320 |
| Camera resolution | 800 × 600 |
| Inference device | CPU |
| Confidence threshold | 0.40 |
| NMS IoU threshold | 0.45 |
| Benchmark duration | 600 seconds |
| Target FPS | 2 |
| Target inference requests | 1,200 |
| Resource sampling interval | 5 seconds |
| Warm-up requests | 5 |

## Benchmark Results

| Metric | E4 | E5 |
|---|---:|---:|
| Docker disk usage (MB) | 846 | 209 |
| Docker content size (MB) | 216 | 54.6 |
| Average host CPU (%) | 26.571 | 24.334 |
| Average container CPU (%) | 91.254 | 83.914 |
| Normalized container CPU (%) | 22.813 | 20.979 |
| Average host RAM (MiB) | 674.989 | 633.364 |
| Average container working-set RAM (MiB) | 113.151 | 58.718 |
| Peak sampled container RAM (MiB) | 124.960 | 59.140 |
| CPU utilization standard deviation | 16.863 | 2.253 |
| Average CPU temperature (°C) | 52.927 | 53.605 |
| Temperature increase (°C) | 10.23 | 7.30 |
| Average inference latency (ms) | 126.200 | 112.758 |
| Average service latency (ms) | 138.301 | 144.539 |
| Average HTTP latency (ms) | 147.246 | 147.622 |
| Average camera pipeline latency (ms) | 164.332 | 164.717 |
| P95 camera pipeline latency (ms) | 217.640 | 213.762 |
| P99 camera pipeline latency (ms) | 505.384 | 236.847 |
| Maximum camera pipeline latency (ms) | 568.297 | 311.875 |
| Successful requests | 1,200 | 1,200 |
| Failed requests | 0 | 0 |
| Missed requests | 0 | 0 |
| Actual FPS | 2.0 | 2.0 |
| Final throttling status | 0x0 | 0x0 |

Container CPU utilization uses the per-core percentage convention. Normalized container CPU utilization expresses consumption relative to the four-core processor's aggregate capacity.

## Performance Improvements

Relative to E4, E5 achieved approximately:

- 75.30% reduction in Docker disk footprint.
- 74.72% reduction in Docker content size.
- 48.11% reduction in container working-set memory.
- 8.04% reduction in average container CPU utilization.
- 10.65% reduction in reported inference latency.
- 53.14% reduction in P99 camera pipeline latency.
- 86.64% reduction in container CPU utilization variability.

Average camera pipeline latency remained approximately equivalent. E5 also exhibited slightly higher average service latency, demonstrating that faster reported inference does not necessarily translate into lower latency at every processing stage.

## Visualizations

### Docker Deployment Footprint

![Docker Footprint](graphs/docker_footprint.png)

### Docker Content Size

![Docker Content Size](graphs/docker_content_size.png)

### Container Memory Consumption

![Container Memory](graphs/average_container_ram.png)

![Container Memory Over Time](graphs/container_ram_over_time.png)

### CPU Utilization

![Host CPU](graphs/average_host_cpu.png)

![Host CPU Over Time](graphs/host_cpu_over_time.png)

![Container CPU Over Time](graphs/container_cpu_over_time.png)

![CPU Variability](graphs/cpu_variability.png)

### Host Memory Consumption

![Host Memory](graphs/host_ram_over_time.png)

### Thermal Performance

![Temperature Over Time](graphs/temperature_over_time.png)

![Temperature Increase](graphs/temperature_increase.png)

### Inference and Camera Latency

![Inference Latency](graphs/average_inference_latency.png)

![Camera Latency](graphs/average_camera_latency.png)

![P99 Camera Latency](graphs/p99_camera_latency.png)

![Camera Latency Distribution](graphs/camera_latency_distribution.png)

## Conclusion

E5 is the preferred YOLO26n deployment architecture for the tested workload. Its smaller deployment footprint, reduced memory consumption and improved tail latency make it a suitable candidate for integration with additional Raspberry Pi services.

## Experimental Limitations

- Only one completed benchmark run was evaluated per architecture.
- The workload was limited to two inference requests per second.
- Live camera inputs and starting temperatures were not identical.
- The implementations use different image processing libraries and NCNN runtime builds.
- Electrical power consumption was not directly measured.
- COCO128 was used for architectural benchmarking, not independent wildlife accuracy evaluation.
- Wolf-specific detection accuracy remains unvalidated.

The observed differences describe the complete deployment implementations and cannot be attributed exclusively to the programming language.

## Reproducibility

Generate graphs:

```bash
python benchmarks/scripts/generate_graphs.py --group yolo26n
```

Generate the comparison CSV:

```bash
python benchmarks/scripts/generate_comparison.py --group yolo26n
```

The `e4/` and `e5/` directories contain the original benchmark summaries, request measurements and resource measurements.