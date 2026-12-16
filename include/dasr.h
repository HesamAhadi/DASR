/*
 * DASR-Table v0.9.0 -- C-ABI Header (ABI v2)
 * Apache Arrow-compatible columnar codec with full Arrow LogicalTypes
 * and true File::seek disk-based Column Pruning & Zone-Map Predicate Pushdown.
 */
#ifndef DASR_TABLE_H
#define DASR_TABLE_H

#include <stddef.h>
#include <stdint.h>

#if defined(_WIN32) && defined(DASR_SHARED)
#  define DASR_API __declspec(dllimport)
#else
#  define DASR_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

#define DASR_ABI_VERSION 2u
#define DASR_OK          0
#define DASR_ERR_NULL   -1
#define DASR_ERR_ARG    -2
#define DASR_ERR_CODEC  -3
#define DASR_ERR_PANIC -99

#define DASR_TYPE_INT64   0u
#define DASR_TYPE_STR     1u
#define DASR_TYPE_FLOAT64 2u

#define DASR_LOGICAL_DEFAULT      0u
#define DASR_LOGICAL_BOOL         1u
#define DASR_LOGICAL_INT8         2u
#define DASR_LOGICAL_INT16        3u
#define DASR_LOGICAL_INT32        4u
#define DASR_LOGICAL_UINT8        5u
#define DASR_LOGICAL_UINT16       6u
#define DASR_LOGICAL_UINT32       7u
#define DASR_LOGICAL_FLOAT32      8u
#define DASR_LOGICAL_DATE32       9u
#define DASR_LOGICAL_DATE64      10u
#define DASR_LOGICAL_TS_SEC      11u
#define DASR_LOGICAL_TS_MS       12u
#define DASR_LOGICAL_TS_US       13u
#define DASR_LOGICAL_TS_NS       14u
#define DASR_LOGICAL_LARGE_STR   15u

typedef struct DasrTableBuilder DasrTableBuilder;
typedef struct DasrTableHandle   DasrTableHandle;
typedef struct DasrChunkedHandle DasrChunkedHandle;

DASR_API uint32_t    dasr_abi_version(void);
DASR_API const char *dasr_version_string(void);

DASR_API DasrTableBuilder *dasr_builder_new(size_t num_rows);
DASR_API int32_t dasr_builder_add_i64(DasrTableBuilder *b, const uint8_t *name, size_t name_len, const int64_t *data, const uint8_t *valid_bitmap);
DASR_API int32_t dasr_builder_add_f64(DasrTableBuilder *b, const uint8_t *name, size_t name_len, const double  *data, const uint8_t *valid_bitmap);
DASR_API int32_t dasr_builder_add_str(DasrTableBuilder *b, const uint8_t *name, size_t name_len, const int32_t *offsets, const uint8_t *bytes, const uint8_t *valid_bitmap);
DASR_API int32_t dasr_builder_set_last_logical(DasrTableBuilder *b, uint8_t logical_type, const uint8_t *tz_ptr, size_t tz_len);
DASR_API int32_t dasr_builder_encode(const DasrTableBuilder *b, uint32_t row_group_size, uint8_t order_agnostic, uint32_t threads, uint8_t **out_ptr, size_t *out_len);
DASR_API void    dasr_builder_free(DasrTableBuilder *b);
DASR_API void    dasr_free_bytes(uint8_t *ptr, size_t len);

/* In-Memory Decoding */
DASR_API int32_t dasr_decode(const uint8_t *data, size_t len, uint32_t threads, DasrTableHandle **out_handle);
DASR_API int32_t dasr_decode_projected(const uint8_t *data, size_t len, const uint8_t *cols_csv, size_t cols_csv_len, int32_t group_idx, uint32_t threads, DasrTableHandle **out_handle);
DASR_API int32_t dasr_decode_filter_i64_range(const uint8_t *data, size_t len, const uint8_t *cols_csv, size_t cols_csv_len, const uint8_t *filter_col, size_t filter_col_len, int64_t min_v, int64_t max_v, uint32_t threads, DasrTableHandle **out_handle, uint32_t *out_skipped_groups, uint32_t *out_total_groups);

/* True Disk File::seek Partial I/O Decoding */
DASR_API int32_t dasr_file_read_all(const uint8_t *path, size_t path_len, uint32_t threads, DasrTableHandle **out_handle, uint64_t *out_bytes_read, uint64_t *out_file_size);
DASR_API int32_t dasr_file_read_projected(const uint8_t *path, size_t path_len, const uint8_t *cols_csv, size_t cols_csv_len, int32_t group_idx, uint32_t threads, DasrTableHandle **out_handle, uint64_t *out_bytes_read, uint64_t *out_file_size);
DASR_API int32_t dasr_file_read_filter_i64_range(const uint8_t *path, size_t path_len, const uint8_t *cols_csv, size_t cols_csv_len, const uint8_t *filter_col, size_t filter_col_len, int64_t min_v, int64_t max_v, uint32_t threads, DasrTableHandle **out_handle, uint32_t *out_skipped_groups, uint32_t *out_total_groups, uint64_t *out_bytes_read, uint64_t *out_file_size);

/* Decoded Table Inspection & Zero-Copy Arrow Buffers */
DASR_API size_t  dasr_table_num_rows(const DasrTableHandle *h);
DASR_API size_t  dasr_table_num_cols(const DasrTableHandle *h);
DASR_API int32_t dasr_table_col_info(const DasrTableHandle *h, size_t col_idx, const uint8_t **out_name, size_t *out_name_len, uint8_t *out_type_tag, uint8_t *out_has_nulls);
DASR_API int32_t dasr_table_col_logical(const DasrTableHandle *h, size_t col_idx, uint8_t *out_logical_type, const uint8_t **out_tz_ptr, size_t *out_tz_len);
DASR_API int32_t dasr_table_col_i64(const DasrTableHandle *h, size_t col_idx, const int64_t **out_data, const uint8_t **out_valid_bitmap);
DASR_API int32_t dasr_table_col_f64(const DasrTableHandle *h, size_t col_idx, const double  **out_data, const uint8_t **out_valid_bitmap);
DASR_API int32_t dasr_table_col_str(const DasrTableHandle *h, size_t col_idx, const int32_t **out_offsets, const uint8_t **out_bytes, size_t *out_bytes_len, const uint8_t **out_valid_bitmap);
DASR_API void    dasr_table_free(DasrTableHandle *h);

/* Zero-Copy Chunked Decoding (1 Arrow Chunk per Row-Group) */
DASR_API int32_t dasr_decode_chunked(const uint8_t *data, size_t len, uint32_t threads, DasrChunkedHandle **out_chunked);
DASR_API int32_t dasr_decode_projected_chunked(const uint8_t *data, size_t len, const uint8_t *cols_csv, size_t cols_csv_len, int32_t group_idx, uint32_t threads, DasrChunkedHandle **out_chunked);
DASR_API int32_t dasr_file_read_all_chunked(const uint8_t *path, size_t path_len, uint32_t threads, DasrChunkedHandle **out_chunked, uint64_t *out_bytes_read, uint64_t *out_file_size);
DASR_API int32_t dasr_file_read_projected_chunked(const uint8_t *path, size_t path_len, const uint8_t *cols_csv, size_t cols_csv_len, int32_t group_idx, uint32_t threads, DasrChunkedHandle **out_chunked, uint64_t *out_bytes_read, uint64_t *out_file_size);
DASR_API size_t  dasr_chunked_num_chunks(const DasrChunkedHandle *h);
DASR_API size_t  dasr_chunked_num_rows(const DasrChunkedHandle *h);
DASR_API size_t  dasr_chunked_num_cols(const DasrChunkedHandle *h);
DASR_API const DasrTableHandle *dasr_chunked_get_chunk(const DasrChunkedHandle *h, size_t chunk_idx);
DASR_API void    dasr_chunked_free(DasrChunkedHandle *h);

#ifdef __cplusplus
}
#endif
#endif /* DASR_TABLE_H */
