import numpy as np


def xywh_to_xyxy(boxes):
    """
    Convert center-based bounding boxes to corner coordinates.
    """

    converted = np.empty_like(boxes)

    converted[:, 0] = boxes[:, 0] - boxes[:, 2] / 2
    converted[:, 1] = boxes[:, 1] - boxes[:, 3] / 2
    converted[:, 2] = boxes[:, 0] + boxes[:, 2] / 2
    converted[:, 3] = boxes[:, 1] + boxes[:, 3] / 2

    return converted


def calculate_iou(box, boxes):
    """
    Calculate IoU between one box and multiple boxes.
    """

    x1 = np.maximum(box[0], boxes[:, 0])
    y1 = np.maximum(box[1], boxes[:, 1])

    x2 = np.minimum(box[2], boxes[:, 2])
    y2 = np.minimum(box[3], boxes[:, 3])

    intersection = (
        np.maximum(0, x2 - x1)
        * np.maximum(0, y2 - y1)
    )

    area1 = (
        max(0, box[2] - box[0])
        * max(0, box[3] - box[1])
    )

    area2 = (
        np.maximum(0, boxes[:, 2] - boxes[:, 0])
        * np.maximum(0, boxes[:, 3] - boxes[:, 1])
    )

    union = area1 + area2 - intersection

    return np.divide(
        intersection,
        union,
        out=np.zeros_like(intersection),
        where=union > 0
    )


def non_max_suppression(
    boxes,
    scores,
    class_ids,
    iou_threshold=0.45,
    max_detections=300
):
    """
    Perform class-aware non-maximum suppression.
    """

    order = np.argsort(-scores, kind="stable")

    keep = []

    while order.size > 0:

        current = order[0]

        keep.append(current)

        if len(keep) >= max_detections:
            break

        remaining = order[1:]

        if remaining.size == 0:
            break

        ious = calculate_iou(
            boxes[current],
            boxes[remaining]
        )

        same_class = (
            class_ids[remaining] == class_ids[current]
        )

        suppress = (
            (ious > iou_threshold) & same_class
        )

        order = remaining[~suppress]

    return np.asarray(keep, dtype=np.int64)


def scale_boxes(
    boxes,
    scale,
    pad_x,
    pad_y,
    original_width,
    original_height
):
    """
    Reverse letterboxing and restore original coordinates.
    """

    boxes = boxes.copy()

    boxes[:, [0, 2]] -= pad_x
    boxes[:, [1, 3]] -= pad_y

    boxes /= scale

    boxes[:, [0, 2]] = np.clip(
        boxes[:, [0, 2]],
        0,
        original_width
    )

    boxes[:, [1, 3]] = np.clip(
        boxes[:, [1, 3]],
        0,
        original_height
    )

    return boxes


def postprocess(
    output,
    class_names,
    scale,
    pad_x,
    pad_y,
    original_width,
    original_height,
    confidence_threshold=0.40,
    iou_threshold=0.45,
    max_detections=300
):
    """
    Convert raw YOLO11n NCNN predictions into detections.
    """

    output = np.asarray(output, dtype=np.float32)

    expected_channels = 4 + len(class_names)

    if (
        output.ndim != 2
        or output.shape[0] != expected_channels
    ):
        raise ValueError(
            f"Unexpected output shape: {output.shape}"
        )

    # Convert (84, 2100) into (2100, 84)
    predictions = output.T

    # Extract bounding boxes and class probabilities
    boxes = predictions[:, :4]
    class_scores = predictions[:, 4:]

    # Find the most probable class for each candidate
    class_ids = np.argmax(class_scores, axis=1)

    scores = class_scores[
        np.arange(len(class_scores)),
        class_ids
    ]

    # Remove low-confidence or invalid predictions
    valid = (
        (scores > confidence_threshold)
        & np.isfinite(scores)
        & np.all(np.isfinite(boxes), axis=1)
        & (boxes[:, 2] > 0)
        & (boxes[:, 3] > 0)
    )

    boxes = boxes[valid]
    scores = scores[valid]
    class_ids = class_ids[valid]

    if len(boxes) == 0:
        return []

    # Convert center coordinates into corner coordinates
    boxes = xywh_to_xyxy(boxes)

    # Eliminate duplicate detections
    keep = non_max_suppression(
        boxes,
        scores,
        class_ids,
        iou_threshold,
        max_detections
    )

    boxes = boxes[keep]
    scores = scores[keep]
    class_ids = class_ids[keep]

    # Restore original image coordinates
    boxes = scale_boxes(
        boxes,
        scale,
        pad_x,
        pad_y,
        original_width,
        original_height
    )

    detections = []

    for box, score, class_id in zip(
        boxes,
        scores,
        class_ids
    ):

        x1, y1, x2, y2 = box.tolist()

        detections.append({
            "class_id": int(class_id),
            "class_name": class_names[int(class_id)],
            "confidence": round(float(score), 4),
            "bounding_box": {
                "x1": round(x1, 2),
                "y1": round(y1, 2),
                "x2": round(x2, 2),
                "y2": round(y2, 2)
            }
        })

    return detections