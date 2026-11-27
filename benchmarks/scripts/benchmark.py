import argparse
import csv
import json
import math
import os
import statistics
import subprocess
import threading
import time
import urllib.request

from live_camera import LiveCamera
from pathlib import Path
from datetime import datetime


# ==========================================
# Configuration
# ==========================================

parser = argparse.ArgumentParser()

parser.add_argument("--experiment", required=True)
parser.add_argument("--container", required=True)
parser.add_argument("--duration", type=int, default=600)
parser.add_argument("--fps", type=float, default=2)
parser.add_argument("--interval", type=int, default=5)

args = parser.parse_args()

if min(args.duration, args.fps, args.interval) <= 0:
    parser.error("Duration, FPS and interval must be positive")

BASE = Path(__file__).resolve().parent
RESULTS = BASE / "results"

RESULTS.mkdir(exist_ok=True)

URL = "http://127.0.0.1:8001/predict"

MAX_TEMP = 80.0
CPU_CORES = os.cpu_count()

CAMERA = None

STOP = threading.Event()

REQUESTS = []
RESOURCES = []

STOP_REASON = "Completed"


# ==========================================
# Output files
# ==========================================

STAMP = datetime.now().strftime("%Y%m%d_%H%M%S")

PREFIX = RESULTS / f"{args.experiment}_{STAMP}"

RESOURCE_FILE = Path(f"{PREFIX}_resources.csv")
REQUEST_FILE = Path(f"{PREFIX}_requests.csv")
SUMMARY_FILE = Path(f"{PREFIX}_summary.json")


# ==========================================
# Linux system measurements
# ==========================================

def read_key_values(path):

    return {
        line.split()[0]: int(line.split()[1])
        for line in Path(path).read_text().splitlines()
    }


def get_host_cpu():

    fields = Path("/proc/stat").read_text().splitlines()[0]

    values = list(map(int, fields.split()[1:9]))

    idle = values[3] + values[4]

    return sum(values), idle


def get_host_memory():

    info = read_key_values("/proc/meminfo")

    total = info["MemTotal:"]
    available = info["MemAvailable:"]

    used = total - available

    return used / 1024, 100 * used / total


def get_temperature():

    return int(
        Path("/sys/class/thermal/thermal_zone0/temp")
        .read_text()
    ) / 1000


def get_frequency():

    values = []

    for path in Path("/sys/devices/system/cpu").glob(
        "cpu[0-9]*/cpufreq/scaling_cur_freq"
    ):
        values.append(int(path.read_text()) / 1000)

    return statistics.mean(values) if values else None


def get_throttling():

    return subprocess.check_output(
        ["vcgencmd", "get_throttled"],
        text=True,
        timeout=3
    ).strip().split("=")[-1]


# ==========================================
# Locate container cgroup
# ==========================================

def get_container_cgroup():

    pid = subprocess.check_output(
        [
            "docker", "inspect",
            "--format", "{{.State.Pid}}",
            args.container
        ],
        text=True
    ).strip()

    if int(pid) <= 0:
        raise RuntimeError("Container is not running")

    lines = Path(f"/proc/{pid}/cgroup").read_text()

    for line in lines.splitlines():

        if line.startswith("0::"):

            relative = line.split("::", 1)[1]

            return Path("/sys/fs/cgroup") / relative.lstrip("/")

    raise RuntimeError("Container cgroup not found")


CGROUP = get_container_cgroup()


def get_container_cpu():

    values = read_key_values(CGROUP / "cpu.stat")

    return values["usage_usec"]


def get_container_memory():

    total = int(
        (CGROUP / "memory.current").read_text()
    )

    stats = read_key_values(CGROUP / "memory.stat")

    working_set = max(
        0,
        total - stats.get("inactive_file", 0)
    )

    return total / 1048576, working_set / 1048576


# ==========================================
# HTTP inference request
# ==========================================

BOUNDARY = "WhereWolfBenchmarkBoundary"

#BODY = (
#    (
#        f"--{BOUNDARY}\r\n"
#        'Content-Disposition: form-data; '
#        'name="file"; filename="test.jpg"\r\n'
#        "Content-Type: image/jpeg\r\n\r\n"
#    ).encode()
#    + IMAGE
#    + f"\r\n--{BOUNDARY}--\r\n".encode()
#)

def predict(timeout=3):

    start = time.monotonic()

    try:

        # Capture a real-time camera frame

        frame, image_bytes = CAMERA.capture()


        # Construct multipart HTTP request

        body = (
            (
                f"--{BOUNDARY}\r\n"
                'Content-Disposition: form-data; '
                'name="file"; filename="frame.jpg"\r\n'
                "Content-Type: image/jpeg\r\n\r\n"
            ).encode()
            + image_bytes
            + f"\r\n--{BOUNDARY}--\r\n".encode()
        )


        request = urllib.request.Request(
            URL,
            data=body,
            headers={
                "Content-Type":
                    f"multipart/form-data; boundary={BOUNDARY}"
            },
            method="POST"
        )


        # Execute inference

        http_start = time.monotonic()

        with urllib.request.urlopen(
            request,
            timeout=timeout
        ) as response:

            data = json.loads(response.read())


        http_latency = (
            time.monotonic() - http_start
        ) * 1000


        # Draw detections and publish live frame

        CAMERA.publish(frame, data)


        return {
            "success": 1,
            "inference_ms": data["inference_time_ms"],
            "service_latency_ms": data["total_latency_ms"],
            "http_latency_ms": http_latency,
            "camera_pipeline_ms":
                (time.monotonic() - start) * 1000,
            "detections": data["detection_count"],
            "error": ""
        }

    except Exception as error:

        return {
            "success": 0,
            "inference_ms": "",
            "service_latency_ms": "",
            "http_latency_ms": "",
            "camera_pipeline_ms":
                (time.monotonic() - start) * 1000,
            "detections": "",
            "error": str(error)
        }

# ==========================================
# Fixed-rate inference workload
# ==========================================

def run_workload(start):

    period = 1 / args.fps
    deadline = start + args.duration
    slot = 0

    fields = [
    "request_slot",
    "elapsed_seconds",
    "success",
    "inference_ms",
    "service_latency_ms",
    "http_latency_ms",
    "camera_pipeline_ms",
    "detections",
    "error"
    ]

    with REQUEST_FILE.open("w", newline="") as file:

        writer = csv.DictWriter(file, fieldnames=fields)

        writer.writeheader()

        while not STOP.is_set():

            scheduled = start + slot * period

            if scheduled >= deadline:
                break

            delay = scheduled - time.monotonic()

            if delay > 0 and STOP.wait(delay):
                break

            now = time.monotonic()

            if now >= deadline:
                break

            # Skip missed slots rather than sending bursts.
            if now >= scheduled + period:
                slot += 1
                continue

            result = predict(
                timeout=min(3, max(0.1, deadline - now))
            )

            row = {
                "request_slot": slot,
                "elapsed_seconds": round(now - start, 3),
                **result
            }

            REQUESTS.append(row)

            writer.writerow(row)
            file.flush()

            slot += 1


# ==========================================
# Resource monitoring
# ==========================================

def monitor_resources(start):

    global STOP_REASON

    previous_total, previous_idle = get_host_cpu()

    previous_container_cpu = get_container_cpu()

    previous_time = start

    fields = [
        "elapsed_seconds",
        "host_cpu_percent",
        "container_cpu_percent",
        "container_cpu_normalized_percent",
        "host_ram_mib",
        "host_ram_percent",
        "container_memory_total_mib",
        "container_ram_mib",
        "temperature_c",
        "cpu_frequency_mhz",
        "throttling"
    ]

    with RESOURCE_FILE.open("w", newline="") as file:

        writer = csv.DictWriter(file, fieldnames=fields)

        writer.writeheader()

        next_sample = start + args.interval

        while not STOP.is_set():

            remaining = next_sample - time.monotonic()

            if remaining > 0 and STOP.wait(remaining):
                break

            now = time.monotonic()

            elapsed = now - start

            total, idle = get_host_cpu()

            delta_total = total - previous_total
            delta_idle = idle - previous_idle

            host_cpu = (
                100 * (delta_total - delta_idle)
                / max(1, delta_total)
            )

            container_cpu = get_container_cpu()

            cpu_percent = (
                100 * (container_cpu - previous_container_cpu)
                / max(0.001, now - previous_time)
                / 1_000_000
            )

            normalized_cpu = cpu_percent / CPU_CORES

            host_ram, host_ram_percent = get_host_memory()

            total_ram, container_ram = get_container_memory()

            temperature = get_temperature()

            row = {
                "elapsed_seconds": round(elapsed, 2),
                "host_cpu_percent": round(host_cpu, 2),
                "container_cpu_percent": round(cpu_percent, 2),
                "container_cpu_normalized_percent":
                    round(normalized_cpu, 2),
                "host_ram_mib": round(host_ram, 2),
                "host_ram_percent": round(host_ram_percent, 2),
                "container_memory_total_mib": round(total_ram, 2),
                "container_ram_mib": round(container_ram, 2),
                "temperature_c": temperature,
                "cpu_frequency_mhz": get_frequency(),
                "throttling": get_throttling()
            }

            RESOURCES.append(row)

            writer.writerow(row)
            file.flush()

            print(
                f"[{elapsed:.0f}/{args.duration}s] "
                f"CPU: {host_cpu:.1f}% | "
                f"Container CPU: {cpu_percent:.1f}% | "
                f"Container RAM: {container_ram:.1f} MiB | "
                f"Temp: {temperature:.1f} C",
                flush=True
            )

            previous_total = total
            previous_idle = idle

            previous_container_cpu = container_cpu
            previous_time = now

            if temperature >= MAX_TEMP:

                STOP_REASON = "Thermal safety cutoff"

                print("Temperature limit reached!")

                STOP.set()
                break

            if elapsed >= args.duration:
                break

            next_sample = min(
                next_sample + args.interval,
                start + args.duration
            )


# ==========================================
# Statistical summary
# ==========================================

def percentile(values, p):

    if not values:
        return None

    values = sorted(values)

    index = max(
        0,
        math.ceil(p / 100 * len(values)) - 1
    )

    return round(values[index], 3)


def summarize(values):

    if not values:
        return None

    return {
        "mean": round(statistics.mean(values), 3),
        "median": round(statistics.median(values), 3),
        "minimum": round(min(values), 3),
        "maximum": round(max(values), 3),
        "std_dev": round(statistics.pstdev(values), 3),
        "p95": percentile(values, 95),
        "p99": percentile(values, 99)
    }


# ==========================================
# Execute benchmark
# ==========================================

print("=" * 50)
print("WHERE-WOLF BENCHMARK")
print("Experiment:", args.experiment)
print("Container:", args.container)
print("Duration:", args.duration, "seconds")
print("Target FPS:", args.fps)
print("=" * 50)
CAMERA = LiveCamera()

CAMERA.start_stream()
print("Warming up model with 5 requests...")

for _ in range(5):

    result = predict()

    if not result["success"]:
        raise RuntimeError(result["error"])


initial_temp = get_temperature()
initial_throttling = get_throttling()

if initial_temp >= MAX_TEMP:
    raise RuntimeError("Starting temperature too high")

print("Starting temperature:", initial_temp, "C")
print("Benchmark started")

start = time.monotonic()

workload = threading.Thread(
    target=run_workload,
    args=(start,)
)

workload.start()

try:

    monitor_resources(start)

except KeyboardInterrupt:

    STOP_REASON = "Interrupted by user"

except Exception as error:

    STOP_REASON = f"Monitoring error: {error}"

finally:
    STOP.set()

    workload.join()
    duration = time.monotonic() - start
 
    final_temp = get_temperature()
    final_throttling = get_throttling()

    CAMERA.close()

    final_temp = get_temperature()
    final_throttling = get_throttling()

    # Stop this container before the next experiment.
    subprocess.run(
        ["docker", "stop", args.container],
        check=False
    )


successful = [
    row for row in REQUESTS
    if row["success"] == 1
]

summary = {
    "experiment": args.experiment,
    "stop_reason": STOP_REASON,
    "duration_seconds": round(duration, 2),
    "target_fps": args.fps,
    "target_requests": int(args.duration * args.fps),
    "attempted_requests": len(REQUESTS),
    "missed_requests": max(0, int(args.duration * args.fps) - len(REQUESTS)),
    "successful_requests": len(successful),
    "failed_requests": len(REQUESTS) - len(successful),
    "actual_fps": round(len(successful) / duration, 3),
    "resource_samples": len(RESOURCES),
    "starting_temperature": initial_temp,
    "final_temperature": final_temp,
    "temperature_increase": round(final_temp - initial_temp, 2),
    "initial_throttling": initial_throttling,
    "final_throttling": final_throttling
}

for key in [
    "host_cpu_percent",
    "container_cpu_percent",
    "container_cpu_normalized_percent",
    "host_ram_mib",
    "container_memory_total_mib",
    "container_ram_mib",
    "temperature_c",
    "cpu_frequency_mhz"
]:

    summary[key] = summarize([
        row[key]
        for row in RESOURCES
        if row[key] is not None
    ])

for key in [
    "inference_ms",
    "service_latency_ms",
    "http_latency_ms",
    "camera_pipeline_ms"
]:

    summary[key] = summarize([
        row[key] for row in successful
    ])

SUMMARY_FILE.write_text(
    json.dumps(summary, indent=4)
)

print("\nBENCHMARK FINISHED")
print(json.dumps(summary, indent=4))

print("\nResults saved:")
print(RESOURCE_FILE)
print(REQUEST_FILE)
print(SUMMARY_FILE)
