import json
import yaml
from pathlib import Path


source = Path(
    "models/yolo11n_ncnn_model/metadata.yaml"
)

destination = Path(
    "../detection-rust/models/"
    "yolo11n_ncnn_model/metadata.json"
)


with source.open("r", encoding="utf-8") as file:
    metadata = yaml.safe_load(file)


raw_names = metadata["names"]


if isinstance(raw_names, dict):

    indexed_names = {
        int(key): value
        for key, value in raw_names.items()
    }

    assert sorted(indexed_names) == list(
        range(len(indexed_names))
    )

    names = [
        indexed_names[index]
        for index in range(len(indexed_names))
    ]

elif isinstance(raw_names, list):

    names = raw_names

else:

    raise ValueError("Invalid class names")


assert len(names) == 80
assert metadata["imgsz"] == [320, 320]
assert not metadata.get("end2end", False)


rust_metadata = {

    "model": "YOLO11n",

    "task": metadata["task"],

    "imgsz": metadata["imgsz"],

    "stride": metadata["stride"],

    "end2end": metadata.get("end2end", False),

    "names": names,
}


with destination.open(
    "w", encoding="utf-8"
) as file:

    json.dump(
        rust_metadata,
        file,
        indent=4
    )


print("Metadata exported successfully")
print("Destination:", destination)
print("Number of classes:", len(names))
print("Class 59:", names[59])