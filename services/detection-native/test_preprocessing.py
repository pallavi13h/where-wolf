import cv2
import numpy as np

from app.preprocessing import preprocess, letterbox


image = cv2.imread("test.jpg")

if image is None:
    raise RuntimeError("Unable to load test.jpg")


print("Original image")
print("Shape:", image.shape)
print("Data type:", image.dtype)
print("Minimum:", image.min())
print("Maximum:", image.max())


padded, _, _, _ = letterbox(image, 320)

cv2.imwrite("letterboxed.jpg", padded)


tensor, scale, pad_x, pad_y = preprocess(
    image,
    image_size=320
)


print("\nPreprocessed image")
print("Shape:", tensor.shape)
print("Data type:", tensor.dtype)
print("Minimum:", tensor.min())
print("Maximum:", tensor.max())

print("\nTransformation parameters")
print("Scaling factor:", scale)
print("Horizontal padding:", pad_x)
print("Vertical padding:", pad_y)

print("\nMemory layout")
print("C-contiguous:", tensor.flags["C_CONTIGUOUS"])


assert tensor.shape == (3, 320, 320)
assert tensor.dtype == np.float32
assert tensor.min() >= 0.0
assert tensor.max() <= 1.0
assert tensor.flags["C_CONTIGUOUS"]

print("\nAll preprocessing tests passed.")