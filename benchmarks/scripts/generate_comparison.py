
import argparse
import csv
import json
from pathlib import Path


BASE = Path(__file__).resolve().parent.parent
RESULTS = BASE / "results"


EXPERIMENTS = {
    "E1": {
        "model": "YOLO11n",
        "language": "Python",
        "backend": "Ultralytics NCNN",
        "directory": RESULTS / "yolo11n" / "e1",
        "docker_disk_mb": 2400,
        "docker_content_mb": 549,
    },
    "E2": {
        "model": "YOLO11n",
        "language": "Python",
        "backend": "Native NCNN",
        "directory": RESULTS / "yolo11n" / "e2",
        "docker_disk_mb": 848,
        "docker_content_mb": 217,
    },
    "E3": {
        "model": "YOLO11n",
        "language": "Rust",
        "backend": "Native NCNN",
        "directory": RESULTS / "yolo11n" / "e3",
        "docker_disk_mb": 210,
        "docker_content_mb": 55.4,
    },
    "E4": {
        "model": "YOLO26n",
        "language": "Python",
        "backend": "Native NCNN",
        "directory": RESULTS / "yolo26n" / "e4",
        "docker_disk_mb": 846,
        "docker_content_mb": 216,
    },
    "E5": {
        "model": "YOLO26n",
        "language": "Rust",
        "backend": "Native NCNN",
        "directory": RESULTS / "yolo26n" / "e5",
        "docker_disk_mb": 209,
        "docker_content_mb": 54.6,
    },

    "E7": {
        "model": "YOLO26n V3",
        "language": "Rust",
        "backend": "Native NCNN",
        "directory": RESULTS / "yolo26n" / "e7",
        "docker_disk_mb": 209,
        "docker_content_mb": 54.6,
    },

}


GROUPS = {
    "yolo11n": ["E1", "E2", "E3"],
    "yolo26n": ["E4", "E5", "E7"],
    "all": ["E1", "E2", "E3", "E4", "E5", "E7"],
    "coco_vs_custom": ["E5", "E7"],
}


RESOURCE_METRICS = [
    "host_cpu_percent",
    "container_cpu_percent",
    "container_cpu_normalized_percent",
    "host_ram_mib",
    "container_memory_total_mib",
    "container_ram_mib",
    "temperature_c",
    "cpu_frequency_mhz",
]


LATENCY_METRICS = [
    "inference_ms",
    "service_latency_ms",
    "http_latency_ms",
    "camera_pipeline_ms",
]


STATISTICS = [
    "mean",
    "median",
    "minimum",
    "maximum",
    "std_dev",
    "p95",
    "p99",
]


def load_summary(experiment):

    directory = EXPERIMENTS[experiment]["directory"]

    files = sorted(
        directory.glob(f"{experiment}_20*_summary.json")
    )

    if len(files) != 1:
        raise RuntimeError(
            f"{experiment}: expected exactly one summary, "
            f"found {len(files)}"
        )

    path = files[0]

    summary = json.loads(
        path.read_text(encoding="utf-8")
    )

    if summary["experiment"] != experiment:
        raise RuntimeError(
            f"Experiment mismatch in {path}"
        )

    if summary["stop_reason"] != "Completed":
        raise RuntimeError(
            f"{experiment}: benchmark did not complete"
        )

    return summary, path.name


def build_row(experiment):

    config = EXPERIMENTS[experiment]

    summary, source = load_summary(experiment)

    row = {
        "experiment": experiment,
        "model": config["model"],
        "language": config["language"],
        "backend": config["backend"],
        "source_summary": source,

        "docker_disk_mb": config["docker_disk_mb"],
        "docker_content_mb": config["docker_content_mb"],

        "duration_seconds": summary["duration_seconds"],
        "target_fps": summary["target_fps"],
        "actual_fps": summary["actual_fps"],

        "target_requests": summary["target_requests"],
        "attempted_requests": summary["attempted_requests"],
        "successful_requests": summary["successful_requests"],
        "failed_requests": summary["failed_requests"],
        "missed_requests": summary["missed_requests"],
        "resource_samples": summary["resource_samples"],

        "starting_temperature": summary["starting_temperature"],
        "final_temperature": summary["final_temperature"],
        "temperature_increase": summary["temperature_increase"],

        "initial_throttling": summary["initial_throttling"],
        "final_throttling": summary["final_throttling"],
        "stop_reason": summary["stop_reason"],
    }

    attempted = summary["attempted_requests"]

    row["success_rate_percent"] = (
        round(
            100 * summary["successful_requests"] / attempted,
            4
        )
        if attempted else 0
    )

    for metric in RESOURCE_METRICS + LATENCY_METRICS:

        for statistic in STATISTICS:

            column = f"{metric}_{statistic}"

            row[column] = summary[metric][statistic]

    return row


def generate_comparison(group):

    rows = [
        build_row(experiment)
        for experiment in GROUPS[group]
    ]

    output_directory = RESULTS / group

    output_directory.mkdir(
        parents=True,
        exist_ok=True
    )

    output_file = output_directory / "comparison.csv"

    with output_file.open(
        "w",
        newline="",
        encoding="utf-8"
    ) as file:

        writer = csv.DictWriter(
            file,
            fieldnames=list(rows[0].keys())
        )

        writer.writeheader()
        writer.writerows(rows)

    print(f"Generated: {output_file}")
    print(f"Experiments: {len(rows)}")
    print(f"Columns: {len(rows[0])}")


if __name__ == "__main__":

    parser = argparse.ArgumentParser(
        description="Generate Where-Wolf benchmark comparisons"
    )

    parser.add_argument(
        "--group",
        choices=list(GROUPS.keys()),
        required=True
    )

    args = parser.parse_args()

    generate_comparison(args.group)
