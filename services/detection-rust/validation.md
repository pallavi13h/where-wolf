# E3 — Rust NCNN Numerical Validation

## Objective

Validate the consistency of the Rust-based NCNN inference pipeline against the E2 Python-based native NCNN implementation.

## Experimental Configuration

- Model: YOLO11n
- NCNN source release: 20261020
- NCNN commit: 7e36d25cb153092ba87a60530455c7376fedf452
- Input resolution: 320 × 320
- Input tensor shape: (3, 320, 320)
- Output tensor shape: (84, 2100)
- Confidence threshold: 0.40
- NMS IoU threshold: 0.45
- Development architecture: Linux AMD64
- Rust build profile: Release

## Experiment A — Independent Preprocessing

E2 uses OpenCV for image decoding and resizing.

E3 uses the Rust image crate with Triangle resizing.

Both implementations use equivalent letterbox geometry, RGB channel ordering and normalization.

| Metric | E2 | E3 |
|---|---:|---:|
| Class ID | 59 | 59 |
| Confidence | 0.7562 | 0.7992 |
| x1 | 0.41 | 0.52 |
| y1 | 17.48 | 15.70 |
| x2 | 543.85 | 546.04 |
| y2 | 471.05 | 471.15 |

## Experiment B — Identical Input Tensor

The E2 preprocessed tensor was exported as little-endian float32 data and supplied directly to the Rust NCNN inference pipeline.

Tensor comparison:

- Mean absolute difference: 0.00150983
- Maximum absolute difference: 0.03137256

| Metric | E2 | E3 with E2 tensor |
|---|---:|---:|
| Class ID | 59 | 59 |
| Confidence | 0.7562 | 0.7562 |
| x1 | 0.41 | 0.41 |
| y1 | 17.48 | 17.48 |
| x2 | 543.85 | 543.85 |
| y2 | 471.05 | 471.05 |

## Conclusion

The Rust-based NCNN inference and post-processing pipeline reproduced the reported E2 detection exactly at the displayed numerical precision when supplied with an identical input tensor.

The observed differences in end-to-end predictions originate from differences in image preprocessing.

The Rust image crate will be retained to minimize external dependencies and investigate deployment efficiency.

## Limitations

Validation has been performed using one real test image. Full raw tensor equivalence, dataset-level detection accuracy and ARM64 performance remain to be evaluated.

Development-container latency measurements are preliminary and are not representative of controlled Raspberry Pi benchmarking.