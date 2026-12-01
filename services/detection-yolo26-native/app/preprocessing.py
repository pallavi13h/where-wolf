import cv2
import numpy as np


def letterbox(image, image_size=320):
    """
    Resize an image while preserving its aspect ratio.
    Add padding to produce a square image.
    """

    original_height, original_width = image.shape[:2]

    # Calculate scaling factor
    scale = min(
        image_size / original_width,
        image_size / original_height
    )

    # Calculate resized dimensions
    new_width = max(1, round(original_width * scale))
    new_height = max(1, round(original_height * scale))

    # Resize the original image
    resized = cv2.resize(
        image,
        (new_width, new_height),
        interpolation=cv2.INTER_LINEAR
    )

    # Calculate required padding
    dw = (image_size - new_width) / 2
    dh = (image_size - new_height) / 2

    top = round(dh - 0.1)
    bottom = round(dh + 0.1)
    left = round(dw - 0.1)
    right = round(dw + 0.1)

    # Add gray padding
    padded = cv2.copyMakeBorder(
        resized,
        top,
        bottom,
        left,
        right,
        cv2.BORDER_CONSTANT,
        value=(114, 114, 114)
    )

    return padded, scale, left, top


def preprocess(image, image_size=320):
    """
    Convert an OpenCV image into an NCNN input tensor.
    """

    # Step 1: Letterbox
    image, scale, pad_x, pad_y = letterbox(
        image,
        image_size
    )

    # Step 2: BGR to RGB
    image = cv2.cvtColor(
        image,
        cv2.COLOR_BGR2RGB
    )

    # Step 3: HWC to CHW
    image = image.transpose(2, 0, 1)

    # Step 4: Convert to contiguous float32
    image = np.ascontiguousarray(
        image,
        dtype=np.float32
    )

    # Step 5: Normalize to 0-1
    image /= 255.0

    return image, scale, pad_x, pad_y