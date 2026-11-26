import cv2
import numpy as np
from pathlib import Path

image = cv2.imread("test.jpg")

if image is None:
    raise RuntimeError("Unable to read test.jpg")

height, width = image.shape[:2]

size = 320

scale = min(size / width, size / height)

new_width = max(1, round(width * scale))
new_height = max(1, round(height * scale))

resized = cv2.resize(
    image,
    (new_width, new_height),
    interpolation=cv2.INTER_LINEAR
)

dw = (size - new_width) / 2
dh = (size - new_height) / 2

left = round(dw - 0.1)
right = round(dw + 0.1)

top = round(dh - 0.1)
bottom = round(dh + 0.1)

letterboxed = cv2.copyMakeBorder(
    resized,
    top,
    bottom,
    left,
    right,
    cv2.BORDER_CONSTANT,
    value=(114, 114, 114)
)

rgb = cv2.cvtColor(
    letterboxed,
    cv2.COLOR_BGR2RGB
)

tensor = np.ascontiguousarray(
    rgb.transpose(2, 0, 1),
    dtype=np.float32
) / 255.0

output_path = Path(
    "../detection-rust/e2_input.f32"
)

tensor.astype("<f4").tofile(output_path)

print("Tensor exported successfully")
print("Shape:", tensor.shape)
print("Data type:", tensor.dtype)
print("Number of values:", tensor.size)
print("Minimum:", tensor.min())
print("Maximum:", tensor.max())
print("File size:", output_path.stat().st_size)