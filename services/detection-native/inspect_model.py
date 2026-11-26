from pathlib import Path

import ncnn
import numpy as np

MODEL_PATH = (
    Path(__file__).resolve().parent
    / "models"
    / "yolo11n_ncnn_model"
)

PARAM_PATH = MODEL_PATH / "model.ncnn.param"
BIN_PATH = MODEL_PATH / "model.ncnn.bin"

print("Loading NCNN model...")

net = ncnn.Net()

net.opt.use_vulkan_compute = False

param_status = net.load_param(str(PARAM_PATH))
model_status = net.load_model(str(BIN_PATH))

print("Parameter loading status:", param_status)
print("Model loading status:", model_status)

if param_status != 0 or model_status != 0:
    raise RuntimeError("Failed to load NCNN model")

# Create a dummy RGB input image
image = np.zeros(
    (3, 320, 320),
    dtype=np.float32
)

print("Input shape:", image.shape)

# Convert NumPy array into NCNN tensor
input_tensor = ncnn.Mat(image)

# Create inference extractor
extractor = net.create_extractor()

input_status = extractor.input(
    "in0",
    input_tensor
)

if input_status != 0:
    raise RuntimeError("Failed to supply model input")

# Execute inference
output_status, output_tensor = extractor.extract(
    "out0"
)

if output_status != 0:
    raise RuntimeError("Inference failed")

# Convert NCNN output into NumPy
output = np.array(output_tensor)

print("\nInference successful")
print("Output shape:", output.shape)
print("Output data type:", output.dtype)
print("Minimum value:", output.min())
print("Maximum value:", output.max())

print("\nFirst five candidate predictions:")

print(output[:8, :5])