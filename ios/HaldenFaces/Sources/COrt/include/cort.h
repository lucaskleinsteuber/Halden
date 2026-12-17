// A model with one input of numbers, run with ONNX Runtime.
#ifndef HALDEN_CORT_H
#define HALDEN_CORT_H

#include <stddef.h>
#include <stdint.h>

typedef struct cort_model cort_model;

// NULL on failure, with the reason in `error`.
cort_model *cort_open(const char *path, int threads, char *error, size_t error_size);
void cort_close(cort_model *model);

// Runs the model and copies the outputs asked for. `names` NULL: the model's first output
// (`count` 1). Each `values[i]` must be freed with free(). 0 on success.
int cort_run(cort_model *model, float *input, size_t input_count, const int64_t *shape,
             size_t dimensions, const char *const *names, size_t count, float **values,
             size_t *lengths, char *error, size_t error_size);

#endif
