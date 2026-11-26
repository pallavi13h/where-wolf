use std::ffi::{CString, c_void};
use std::ptr::{self, NonNull};
use std::slice;

use crate::ffi;

// ========================================
// NCNN Tensor
// ========================================

struct NcnnMat {
    ptr: NonNull<c_void>,
}

impl Drop for NcnnMat {
    fn drop(&mut self) {
        unsafe {
            ffi::ncnn_mat_destroy(self.ptr.as_ptr());
        }
    }
}

// ========================================
// NCNN Extractor
// ========================================

struct NcnnExtractor {
    ptr: NonNull<c_void>,
}

impl Drop for NcnnExtractor {
    fn drop(&mut self) {
        unsafe {
            ffi::ncnn_extractor_destroy(self.ptr.as_ptr());
        }
    }
}

// ========================================
// Inference Output
// ========================================

pub struct InferenceOutput {
    pub width: usize,
    pub height: usize,
    pub data: Vec<f32>,
}

// ========================================
// NCNN Model
// ========================================

pub struct NcnnModel {
    net: NonNull<c_void>,
}

impl NcnnModel {
    fn new() -> Result<Self, String> {
        let net = unsafe { ffi::ncnn_net_create() };

        let net = NonNull::new(net).ok_or("Failed to create NCNN network")?;

        Ok(Self { net })
    }

    pub fn load(param_path: &str, model_path: &str) -> Result<Self, String> {
        let model = Self::new()?;

        let param_path = CString::new(param_path).map_err(|e| e.to_string())?;

        let model_path = CString::new(model_path).map_err(|e| e.to_string())?;

        // Load architecture
        let param_status =
            unsafe { ffi::ncnn_net_load_param(model.net.as_ptr(), param_path.as_ptr()) };

        if param_status != 0 {
            return Err(format!("Failed to load parameters: {}", param_status));
        }

        // Load trained weights
        let model_status =
            unsafe { ffi::ncnn_net_load_model(model.net.as_ptr(), model_path.as_ptr()) };

        if model_status != 0 {
            return Err(format!("Failed to load weights: {}", model_status));
        }

        Ok(model)
    }

    pub fn infer(&mut self, input: &[f32]) -> Result<InferenceOutput, String> {
        const WIDTH: usize = 320;
        const HEIGHT: usize = 320;
        const CHANNELS: usize = 3;

        const CHANNEL_SIZE: usize = WIDTH * HEIGHT;

        const INPUT_SIZE: usize = CHANNEL_SIZE * CHANNELS;

        // Validate input size
        if input.len() != INPUT_SIZE {
            return Err(format!(
                "Expected {} input values, received {}",
                INPUT_SIZE,
                input.len()
            ));
        }

        // Create native NCNN tensor
        let input_ptr = unsafe {
            ffi::ncnn_mat_create_3d(
                WIDTH as i32,
                HEIGHT as i32,
                CHANNELS as i32,
                ptr::null_mut(),
            )
        };

        let input_mat = NcnnMat {
            ptr: NonNull::new(input_ptr).ok_or("Failed to create input tensor")?,
        };

        // Copy RGB channels into native tensor
        for channel in 0..CHANNELS {
            let destination = unsafe {
                ffi::ncnn_mat_get_channel_data(input_mat.ptr.as_ptr(), channel as i32) as *mut f32
            };

            if destination.is_null() {
                return Err("Failed to access tensor memory".into());
            }

            let start = channel * CHANNEL_SIZE;

            unsafe {
                ptr::copy_nonoverlapping(input[start..].as_ptr(), destination, CHANNEL_SIZE);
            }
        }

        // Create inference extractor
        let extractor_ptr = unsafe { ffi::ncnn_extractor_create(self.net.as_ptr()) };

        let extractor = NcnnExtractor {
            ptr: NonNull::new(extractor_ptr).ok_or("Failed to create extractor")?,
        };

        let input_name = CString::new("in0").unwrap();

        let output_name = CString::new("out0").unwrap();

        // Supply input tensor
        let input_status = unsafe {
            ffi::ncnn_extractor_input(
                extractor.ptr.as_ptr(),
                input_name.as_ptr(),
                input_mat.ptr.as_ptr(),
            )
        };

        if input_status != 0 {
            return Err(format!("NCNN input failed: {}", input_status));
        }

        // Execute inference
        let mut output_ptr: *mut c_void = ptr::null_mut();

        let output_status = unsafe {
            ffi::ncnn_extractor_extract(
                extractor.ptr.as_ptr(),
                output_name.as_ptr(),
                &mut output_ptr,
            )
        };

        // Take ownership of any returned output
        let output_mat = NonNull::new(output_ptr).map(|ptr| NcnnMat { ptr });

        if output_status != 0 {
            return Err(format!("NCNN inference failed: {}", output_status));
        }

        let output_mat = output_mat.ok_or("NCNN returned no output tensor")?;

        // Inspect output tensor
        let (dims, width, height, elemsize, elempack) = unsafe {
            (
                ffi::ncnn_mat_get_dims(output_mat.ptr.as_ptr()),
                ffi::ncnn_mat_get_w(output_mat.ptr.as_ptr()),
                ffi::ncnn_mat_get_h(output_mat.ptr.as_ptr()),
                ffi::ncnn_mat_get_elemsize(output_mat.ptr.as_ptr()),
                ffi::ncnn_mat_get_elempack(output_mat.ptr.as_ptr()),
            )
        };

        // Validate expected YOLO11n output
        if dims != 2 || width != 2100 || height != 84 || elemsize != 4 || elempack != 1 {
            return Err(format!(
                "Unexpected output: dims={}, w={}, h={}, \
                 elemsize={}, elempack={}",
                dims, width, height, elemsize, elempack
            ));
        }

        let width = width as usize;
        let height = height as usize;

        // Access native output memory
        let data_ptr = unsafe { ffi::ncnn_mat_get_data(output_mat.ptr.as_ptr()) as *const f32 };

        if data_ptr.is_null() {
            return Err("Output tensor is empty".into());
        }

        // Copy native data into Rust-owned memory
        let output_data = unsafe { slice::from_raw_parts(data_ptr, width * height).to_vec() };

        Ok(InferenceOutput {
            width,
            height,
            data: output_data,
        })
    }
}

// ========================================
// Automatic model cleanup
// ========================================

impl Drop for NcnnModel {
    fn drop(&mut self) {
        unsafe {
            ffi::ncnn_net_destroy(self.net.as_ptr());
        }

        println!("NCNN resources released");
    }
}
