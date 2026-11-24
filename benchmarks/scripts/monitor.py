import time
import csv
import shutil
import subprocess
from datetime import datetime

INTERVAL = 60
RECORDINGS = 5
CONTAINER = "where-wolf-detection"

filename = f"E1_{datetime.now():%Y%m%d_%H%M%S}.csv"


def cpu_times():
    with open("/proc/stat") as f:
        values = list(map(int, f.readline().split()[1:9]))

    return sum(values), values[3] + values[4]


def ram_usage():
    with open("/proc/meminfo") as f:
        memory = {
            line.split(":")[0]: int(line.split()[1])
            for line in f
        }

    total = memory["MemTotal"]
    used = total - memory["MemAvailable"]

    return round(used / 1024, 2), round(used / total * 100, 2)


def temperature():
    with open("/sys/class/thermal/thermal_zone0/temp") as f:
        return round(int(f.read()) / 1000, 2)


def disk_usage():
    total, used, free = shutil.disk_usage("/")

    return round(used / 1024**3, 2), round(used / total * 100, 2)


def container_stats():
    try:
        output = subprocess.check_output(
            [
                "docker", "stats", "--no-stream",
                "--format",
                "{{.CPUPerc}}|{{.MemUsage}}|{{.MemPerc}}",
                CONTAINER
            ],
            text=True,
            timeout=15
        ).strip()

        return output.split("|")

    except Exception:
        return ["N/A", "N/A", "N/A"]


with open(filename, "w", newline="") as f:

    writer = csv.writer(f)

    writer.writerow([
        "Recording",
        "Timestamp",
        "Elapsed_Minutes",
        "CPU_Percent",
        "RAM_Used_MiB",
        "RAM_Percent",
        "Temperature_C",
        "Disk_Used_GiB",
        "Disk_Percent",
        "Container_CPU",
        "Container_Memory",
        "Container_Memory_Percent"
    ])

    f.flush()

    start = time.monotonic()
    previous_total, previous_idle = cpu_times()

    for i in range(1, RECORDINGS + 1):

        deadline = start + i * INTERVAL
        time.sleep(max(0, deadline - time.monotonic()))

        total, idle = cpu_times()

        cpu = round(
            100 * (1 - (idle - previous_idle) /
                   (total - previous_total)), 2
        )

        previous_total, previous_idle = total, idle

        ram_mb, ram_percent = ram_usage()
        temp = temperature()
        disk_gb, disk_percent = disk_usage()
        docker_cpu, docker_ram, docker_ram_percent = container_stats()

        writer.writerow([
            i,
            datetime.now().isoformat(timespec="seconds"),
            i * INTERVAL / 60,
            cpu,
            ram_mb,
            ram_percent,
            temp,
            disk_gb,
            disk_percent,
            docker_cpu,
            docker_ram,
            docker_ram_percent
        ])

        f.flush()
