import argparse
import csv
import json
from pathlib import Path

import matplotlib.pyplot as plt


BASE = Path(__file__).resolve().parent.parent

RESULTS = BASE / "results"

parser = argparse.ArgumentParser(
    description="Where-Wolf Benchmark Visualization"
)

parser.add_argument(
    "--group",
    choices=["yolo11n", "yolo26n", "all", "coco_vs_custom"],
    default="yolo26n",
    help="Experiment group to visualize"
)

args = parser.parse_args()


EXPERIMENT_GROUPS = {
    "yolo11n": ["E1", "E2", "E3"],
    "yolo26n": ["E4", "E5", "E7"],
    "all": ["E1", "E2", "E3", "E4", "E5", "E7"],
    "coco_vs_custom": ["E5", "E7"],
}


EXPERIMENT_DIRECTORIES = {
    "E1": RESULTS / "yolo11n" / "e1",
    "E2": RESULTS / "yolo11n" / "e2",
    "E3": RESULTS / "yolo11n" / "e3",
    "E4": RESULTS / "yolo26n" / "e4",
    "E5": RESULTS / "yolo26n" / "e5",
    "E7": RESULTS / "yolo26n" / "e7",
}


EXPERIMENTS = EXPERIMENT_GROUPS[args.group]

GRAPHS = RESULTS / args.group / "graphs"

GRAPHS.mkdir(parents=True, exist_ok=True)


COLORS = {
    "E1": "#64748b",
    "E2": "#2563eb",
    "E3": "#059669",
    "E4": "#7c3aed",
    "E5": "#ea580c",
    "E7": "#0891b2",
}


DOCKER_DISK_MB = {
    "E1": 2400,
    "E2": 848,
    "E3": 210,
    "E4": 846,
    "E5": 209,
    "E7": 209,
}


DOCKER_CONTENT_MB = {
    "E1": 549,
    "E2": 217,
    "E3": 55.4,
    "E4": 216,
    "E5": 54.6,
    "E7": 54.6,
}


SUMMARIES = {}
RESOURCES = {}
REQUESTS = {}

# Load original benchmark results

for experiment in EXPERIMENTS:

    directory = EXPERIMENT_DIRECTORIES[experiment]

    for suffix in [
        "summary.json",
        "resources.csv",
        "requests.csv",
    ]:

        files = sorted(
            directory.glob(f"{experiment}_20*_{suffix}")
        )

        if len(files) != 1:
            raise RuntimeError(
                f"Expected exactly one {suffix} for "
                f"{experiment}, found {len(files)}"
            )

        path = files[0]

        if suffix == "summary.json":

            SUMMARIES[experiment] = json.loads(
                path.read_text()
            )

        else:

            with path.open(newline="") as file:

                rows = list(csv.DictReader(file))

            if suffix == "resources.csv":

                RESOURCES[experiment] = rows

            else:

                REQUESTS[experiment] = rows


plt.rcParams.update({
    "figure.figsize": (10, 5.5),
    "figure.dpi": 120,
    "font.size": 11,
    "axes.spines.top": False,
    "axes.spines.right": False,
})


def save_graph(filename):

    plt.tight_layout()

    plt.savefig(
        GRAPHS / filename,
        dpi=200,
        bbox_inches="tight"
    )

    plt.close()

    print("Generated:", filename)


def bar_graph(values, title, ylabel, filename):

    plt.figure()

    bars = plt.bar(
        EXPERIMENTS,
        values,
        color=[COLORS[e] for e in EXPERIMENTS],
        width=0.55
    )

    plt.bar_label(
        bars,
        fmt="%.2f",
        padding=4
    )

    plt.ylim(0, max(values) * 1.18)

    plt.title(title)

    plt.ylabel(ylabel)

    plt.grid(
        axis="y",
        alpha=0.2
    )

    save_graph(filename)


def resource_graph(metric, title, ylabel, filename):

    plt.figure()

    for experiment in EXPERIMENTS:

        rows = RESOURCES[experiment]

        elapsed = [
            float(row["elapsed_seconds"]) / 60
            for row in rows
        ]

        values = [
            float(row[metric])
            for row in rows
        ]

        plt.plot(
            elapsed,
            values,
            label=experiment,
            color=COLORS[experiment],
            linewidth=1.6
        )

    plt.title(title)

    plt.xlabel("Elapsed time (minutes)")

    plt.ylabel(ylabel)

    plt.legend()

    plt.grid(alpha=0.2)

    save_graph(filename)


# 1. Docker deployment footprint

# 1. Docker deployment footprint

bar_graph(
    [DOCKER_DISK_MB[e] for e in EXPERIMENTS],
    "Docker Deployment Footprint",
    "Disk usage (MB)",
    "docker_footprint.png"
)

# 2. Docker content size

bar_graph(
    [DOCKER_CONTENT_MB[e] for e in EXPERIMENTS],
    "Docker Content Size",
    "Content size (MB)",
    "docker_content_size.png"
)




# 3. Average container RAM

bar_graph(
    [
        SUMMARIES[e]["container_ram_mib"]["mean"]
        for e in EXPERIMENTS
    ],
    "Average Container Memory Consumption",
    "Memory (MiB)",
    "average_container_ram.png"
)


# 4. Average host CPU

bar_graph(
    [
        SUMMARIES[e]["host_cpu_percent"]["mean"]
        for e in EXPERIMENTS
    ],
    "Average Raspberry Pi CPU Utilization",
    "CPU utilization (%)",
    "average_host_cpu.png"
)


# 5. CPU temperature over time

resource_graph(
    "temperature_c",
    "CPU Temperature During Real-Time Detection",
    "Temperature (°C)",
    "temperature_over_time.png"
)


# 6. Host CPU over time

resource_graph(
    "host_cpu_percent",
    "Raspberry Pi CPU Utilization Over Time",
    "CPU utilization (%)",
    "host_cpu_over_time.png"
)


# 7. Container CPU over time

resource_graph(
    "container_cpu_normalized_percent",
    "Normalized Container CPU Utilization",
    "CPU utilization (%)",
    "container_cpu_over_time.png"
)


# 8. Container RAM over time

resource_graph(
    "container_ram_mib",
    "Container Memory Consumption Over Time",
    "Memory (MiB)",
    "container_ram_over_time.png"
)


# 9. Host RAM over time

resource_graph(
    "host_ram_mib",
    "Raspberry Pi Memory Consumption Over Time",
    "Memory (MiB)",
    "host_ram_over_time.png"
)


# 10. Average inference latency

bar_graph(
    [
        SUMMARIES[e]["inference_ms"]["mean"]
        for e in EXPERIMENTS
    ],
    "Average Reported Inference Latency",
    "Latency (ms)",
    "average_inference_latency.png"
)


# 11. Average complete camera pipeline latency

bar_graph(
    [
        SUMMARIES[e]["camera_pipeline_ms"]["mean"]
        for e in EXPERIMENTS
    ],
    "Average Camera Pipeline Latency",
    "Latency (ms)",
    "average_camera_latency.png"
)


# 12. P99 camera pipeline latency

bar_graph(
    [
        SUMMARIES[e]["camera_pipeline_ms"]["p99"]
        for e in EXPERIMENTS
    ],
    "P99 Camera Pipeline Latency",
    "Latency (ms)",
    "p99_camera_latency.png"
)


# 13. Temperature increase

bar_graph(
    [
        SUMMARIES[e]["temperature_increase"]
        for e in EXPERIMENTS
    ],
    "CPU Temperature Increase",
    "Temperature increase (°C)",
    "temperature_increase.png"
)


# 14. CPU utilization stability

bar_graph(
    [
        SUMMARIES[e]["container_cpu_percent"]["std_dev"]
        for e in EXPERIMENTS
    ],
    "Container CPU Utilization Variability",
    "Standard deviation (percentage points)",
    "cpu_variability.png"
)


# 15. Camera latency distribution

plt.figure()

latency_data = []

for experiment in EXPERIMENTS:

    values = [
        float(row["camera_pipeline_ms"])
        for row in REQUESTS[experiment]
        if row["success"] == "1"
    ]

    latency_data.append(values)


boxplot = plt.boxplot(
    latency_data,
    tick_labels=EXPERIMENTS,
    patch_artist=True,
    showfliers=True
)

for patch, experiment in zip(
    boxplot["boxes"],
    EXPERIMENTS
):

    patch.set_facecolor(COLORS[experiment])

    patch.set_alpha(0.65)


plt.axhline(
    500,
    color="red",
    linestyle="--",
    label="500 ms frame budget"
)

plt.title("Camera Pipeline Latency Distribution")

plt.ylabel("Latency (ms)")

plt.legend()

plt.grid(axis="y", alpha=0.2)

save_graph("camera_latency_distribution.png")


print("\nAll 15 graphs generated successfully.")
print("Output directory:", GRAPHS)