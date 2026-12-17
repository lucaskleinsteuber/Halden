#include "cort.h"

#include <stdlib.h>
#include <string.h>
#include <stdio.h>

#include <onnxruntime/onnxruntime_c_api.h>

struct cort_model {
    const OrtApi *api;
    OrtEnv *env;
    OrtSession *session;
    OrtMemoryInfo *memory;
    char *input;
    char *first_output;
};

static int failed(const OrtApi *api, OrtStatus *status, char *error, size_t size) {
    if (status == NULL) return 0;
    snprintf(error, size, "%s", api->GetErrorMessage(status));
    api->ReleaseStatus(status);
    return 1;
}

static char *name_of(const OrtApi *api, const OrtSession *session, int input, char *error,
                     size_t size) {
    OrtAllocator *allocator = NULL;
    char *name = NULL;
    if (failed(api, api->GetAllocatorWithDefaultOptions(&allocator), error, size)) return NULL;
    OrtStatus *status = input ? api->SessionGetInputName(session, 0, allocator, &name)
                              : api->SessionGetOutputName(session, 0, allocator, &name);
    if (failed(api, status, error, size)) return NULL;
    char *copy = strdup(name);
    allocator->Free(allocator, name);
    return copy;
}

cort_model *cort_open(const char *path, int threads, char *error, size_t error_size) {
    const OrtApi *api = OrtGetApiBase()->GetApi(ORT_API_VERSION);
    cort_model *model = calloc(1, sizeof(cort_model));
    if (api == NULL || model == NULL) {
        snprintf(error, error_size, "ONNX Runtime is not available");
        free(model);
        return NULL;
    }
    model->api = api;
    OrtSessionOptions *options = NULL;
    int bad = failed(api, api->CreateEnv(ORT_LOGGING_LEVEL_ERROR, "halden", &model->env), error,
                     error_size) ||
              failed(api, api->CreateSessionOptions(&options), error, error_size) ||
              failed(api, api->SetIntraOpNumThreads(options, threads), error, error_size) ||
              failed(api, api->CreateSession(model->env, path, options, &model->session), error,
                     error_size) ||
              failed(api,
                     api->CreateCpuMemoryInfo(OrtArenaAllocator, OrtMemTypeDefault, &model->memory),
                     error, error_size);
    if (options != NULL) api->ReleaseSessionOptions(options);
    if (!bad) {
        model->input = name_of(api, model->session, 1, error, error_size);
        model->first_output = name_of(api, model->session, 0, error, error_size);
        bad = model->input == NULL || model->first_output == NULL;
    }
    if (bad) {
        cort_close(model);
        return NULL;
    }
    return model;
}

void cort_close(cort_model *model) {
    if (model == NULL) return;
    if (model->session != NULL) model->api->ReleaseSession(model->session);
    if (model->memory != NULL) model->api->ReleaseMemoryInfo(model->memory);
    if (model->env != NULL) model->api->ReleaseEnv(model->env);
    free(model->input);
    free(model->first_output);
    free(model);
}

int cort_run(cort_model *model, float *input, size_t input_count, const int64_t *shape,
             size_t dimensions, const char *const *names, size_t count, float **values,
             size_t *lengths, char *error, size_t error_size) {
    const OrtApi *api = model->api;
    OrtValue *tensor = NULL;
    if (failed(api,
               api->CreateTensorWithDataAsOrtValue(model->memory, input, input_count * sizeof(float),
                                                   shape, dimensions,
                                                   ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT, &tensor),
               error, error_size))
        return 1;
    const char *first = model->first_output;
    const char *const *wanted = names != NULL ? names : &first;
    const char *input_name = model->input;
    OrtValue **outputs = calloc(count, sizeof(OrtValue *));
    int bad = outputs == NULL ||
              failed(api,
                     api->Run(model->session, NULL, &input_name, (const OrtValue *const *)&tensor, 1,
                              wanted, count, outputs),
                     error, error_size);
    for (size_t i = 0; i < count; i++) {
        values[i] = NULL;
        lengths[i] = 0;
    }
    for (size_t i = 0; !bad && i < count; i++) {
        OrtTensorTypeAndShapeInfo *info = NULL;
        float *data = NULL;
        size_t length = 0;
        bad = failed(api, api->GetTensorTypeAndShape(outputs[i], &info), error, error_size) ||
              failed(api, api->GetTensorShapeElementCount(info, &length), error, error_size) ||
              failed(api, api->GetTensorMutableData(outputs[i], (void **)&data), error, error_size);
        if (info != NULL) api->ReleaseTensorTypeAndShapeInfo(info);
        if (!bad) {
            values[i] = malloc(length * sizeof(float) + 1);
            if (values[i] == NULL) {
                bad = 1;
            } else {
                memcpy(values[i], data, length * sizeof(float));
                lengths[i] = length;
            }
        }
    }
    for (size_t i = 0; outputs != NULL && i < count; i++) {
        if (outputs[i] != NULL) api->ReleaseValue(outputs[i]);
    }
    free(outputs);
    api->ReleaseValue(tensor);
    if (bad) {
        for (size_t i = 0; i < count; i++) {
            free(values[i]);
            values[i] = NULL;
        }
    }
    return bad;
}
