use std::ffi::{c_char, c_int, c_void};

unsafe extern "C" {

    // NCNN version
    pub fn ncnn_version() -> *const c_char;

    // Network management
    pub fn ncnn_net_create() -> *mut c_void;

    pub fn ncnn_net_destroy(net: *mut c_void);

    pub fn ncnn_net_load_param(net: *mut c_void, path: *const c_char) -> c_int;

    pub fn ncnn_net_load_model(net: *mut c_void, path: *const c_char) -> c_int;

    // Tensor management
    pub fn ncnn_mat_create_3d(w: c_int, h: c_int, c: c_int, allocator: *mut c_void) -> *mut c_void;

    pub fn ncnn_mat_destroy(mat: *mut c_void);

    pub fn ncnn_mat_get_data(mat: *mut c_void) -> *mut c_void;

    pub fn ncnn_mat_get_channel_data(mat: *mut c_void, c: c_int) -> *mut c_void;

    pub fn ncnn_mat_get_dims(mat: *mut c_void) -> c_int;

    pub fn ncnn_mat_get_w(mat: *mut c_void) -> c_int;

    pub fn ncnn_mat_get_h(mat: *mut c_void) -> c_int;

    pub fn ncnn_mat_get_elemsize(mat: *mut c_void) -> usize;

    pub fn ncnn_mat_get_elempack(mat: *mut c_void) -> c_int;

    // Extractor management
    pub fn ncnn_extractor_create(net: *mut c_void) -> *mut c_void;

    pub fn ncnn_extractor_destroy(extractor: *mut c_void);

    pub fn ncnn_extractor_input(
        extractor: *mut c_void,
        name: *const c_char,
        mat: *mut c_void,
    ) -> c_int;

    pub fn ncnn_extractor_extract(
        extractor: *mut c_void,
        name: *const c_char,
        mat: *mut *mut c_void,
    ) -> c_int;
}
