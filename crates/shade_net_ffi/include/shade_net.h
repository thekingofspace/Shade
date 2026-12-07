#ifndef SHADE_NET_H
#define SHADE_NET_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define SHADE_NET_EVENT_JOINING 1
#define SHADE_NET_EVENT_JOINED 2
#define SHADE_NET_EVENT_LEFT 3
#define SHADE_NET_EVENT_CHANNEL_JOINED 4
#define SHADE_NET_EVENT_CHANNEL_CLOSED 5
#define SHADE_NET_EVENT_MESSAGE 6
#define SHADE_NET_EVENT_DISCONNECTED 7
#define SHADE_NET_EVENT_CLOSED 8

#define SHADE_NET_DIRECTION_BOTH 0
#define SHADE_NET_DIRECTION_CLIENT_TO_SERVER 1
#define SHADE_NET_DIRECTION_SERVER_TO_CLIENT 2

#define SHADE_NET_RELIABLE 0
#define SHADE_NET_UNRELIABLE 1

#define SHADE_NET_TYPE_NIL 0
#define SHADE_NET_TYPE_BOOL 1
#define SHADE_NET_TYPE_NUMBER 2
#define SHADE_NET_TYPE_STRING 3
#define SHADE_NET_TYPE_BUFFER 4
#define SHADE_NET_TYPE_VECTOR2 5
#define SHADE_NET_TYPE_VECTOR3 6
#define SHADE_NET_TYPE_CFRAME 7
#define SHADE_NET_TYPE_COLOR3 8
#define SHADE_NET_TYPE_UDIM 9
#define SHADE_NET_TYPE_UDIM2 10
#define SHADE_NET_TYPE_RECT 11
#define SHADE_NET_TYPE_RAY 12
#define SHADE_NET_TYPE_COLOR_SEQUENCE 13
#define SHADE_NET_TYPE_NUMBER_SEQUENCE 14
#define SHADE_NET_TYPE_ENUM_ITEM 15
#define SHADE_NET_TYPE_TABLE 16
#define SHADE_NET_TYPE_PACKET 17
#define SHADE_NET_TYPE_ALLOC 18
#define SHADE_NET_TYPE_ASSET 19

typedef struct ShadeNetClient ShadeNetClient;
typedef struct ShadeNetServer ShadeNetServer;
typedef struct ShadeNetWriter ShadeNetWriter;
typedef struct ShadeNetReader ShadeNetReader;
typedef struct ShadeNetValue ShadeNetValue;

typedef struct ShadeNetEvent {
    uint32_t kind;
    uint32_t code;
    uint64_t channel;
    uint64_t client;
    const uint8_t *data;
    size_t data_len;
    const char *text;
    void *internal;
} ShadeNetEvent;

typedef struct ShadeNetServerConfig {
    uint32_t max_clients;
    uint32_t max_channels;
    uint32_t max_message;
    uint64_t bytes_per_second;
    uint32_t messages_per_second;
    int32_t auto_admit;
} ShadeNetServerConfig;

uint32_t shade_net_protocol_version(void);

ShadeNetClient *shade_net_connect(const char *address, const uint8_t *data, size_t data_len, uint32_t timeout_ms, char *error, size_t error_len);
uint64_t shade_net_client_id(const ShadeNetClient *client);
int32_t shade_net_client_connected(const ShadeNetClient *client);
double shade_net_client_ping_ms(const ShadeNetClient *client);
int64_t shade_net_open_channel(ShadeNetClient *client, const char *name, uint32_t wait_ms, char *error, size_t error_len);
int32_t shade_net_leave_channel(ShadeNetClient *client, uint64_t channel, const char *reason);
int32_t shade_net_send(ShadeNetClient *client, uint64_t channel, const uint8_t *payload, size_t len);
int32_t shade_net_poll(ShadeNetClient *client, ShadeNetEvent *event, uint32_t timeout_ms);
void shade_net_close(ShadeNetClient *client, const char *reason);
void shade_net_free(ShadeNetClient *client);

ShadeNetServer *shade_net_host(const char *bind, const ShadeNetServerConfig *config, char *error, size_t error_len);
uint16_t shade_net_server_port(const ShadeNetServer *server);
int64_t shade_net_server_open_channel(ShadeNetServer *server, const char *name, uint32_t direction, uint32_t reliability, uint32_t max_message, char *error, size_t error_len);
int32_t shade_net_server_close_channel(ShadeNetServer *server, uint64_t channel, const char *reason);
int32_t shade_net_server_send(ShadeNetServer *server, uint64_t channel, uint64_t client, const uint8_t *payload, size_t len);
int32_t shade_net_server_admit(ShadeNetServer *server, uint64_t client);
int32_t shade_net_server_kick(ShadeNetServer *server, uint64_t client, const char *reason);
int32_t shade_net_server_poll(ShadeNetServer *server, ShadeNetEvent *event, uint32_t timeout_ms);
void shade_net_server_free(ShadeNetServer *server);

void shade_net_event_free(ShadeNetEvent *event);

ShadeNetWriter *shade_net_writer_new(void);
void shade_net_writer_free(ShadeNetWriter *writer);
void shade_net_writer_reset(ShadeNetWriter *writer);
void shade_net_writer_nil(ShadeNetWriter *writer);
void shade_net_writer_bool(ShadeNetWriter *writer, int32_t value);
void shade_net_writer_number(ShadeNetWriter *writer, double value);
void shade_net_writer_string(ShadeNetWriter *writer, const char *text, size_t len);
void shade_net_writer_buffer(ShadeNetWriter *writer, const uint8_t *data, size_t len);
void shade_net_writer_vector2(ShadeNetWriter *writer, float x, float y);
void shade_net_writer_vector3(ShadeNetWriter *writer, float x, float y, float z);
void shade_net_writer_color3(ShadeNetWriter *writer, float r, float g, float b);
void shade_net_writer_cframe(ShadeNetWriter *writer, const float *components);
void shade_net_writer_enum_item(ShadeNetWriter *writer, const char *enum_name, uint32_t value);
int32_t shade_net_writer_packet(ShadeNetWriter *writer, const uint8_t *data, size_t len);
int32_t shade_net_writer_table(ShadeNetWriter *writer, size_t array_count);
void shade_net_writer_map(ShadeNetWriter *writer, size_t map_count);
void shade_net_writer_end(ShadeNetWriter *writer);
const uint8_t *shade_net_writer_bytes(ShadeNetWriter *writer, size_t *len);
const uint8_t *shade_net_writer_packet_bytes(ShadeNetWriter *writer, size_t *len);

ShadeNetReader *shade_net_reader_new(const uint8_t *data, size_t len);
ShadeNetReader *shade_net_reader_from_packet(const uint8_t *data, size_t len);
void shade_net_reader_free(ShadeNetReader *reader);
size_t shade_net_reader_count(const ShadeNetReader *reader);
const ShadeNetValue *shade_net_reader_get(const ShadeNetReader *reader, size_t index);

uint32_t shade_net_value_type(const ShadeNetValue *value);
int32_t shade_net_value_bool(const ShadeNetValue *value);
double shade_net_value_number(const ShadeNetValue *value);
const uint8_t *shade_net_value_bytes(const ShadeNetValue *value, size_t *len);
const float *shade_net_value_floats(const ShadeNetValue *value, size_t *count);
size_t shade_net_value_array_len(const ShadeNetValue *value);
const ShadeNetValue *shade_net_value_array_get(const ShadeNetValue *value, size_t index);
size_t shade_net_value_map_len(const ShadeNetValue *value);
const ShadeNetValue *shade_net_value_map_key(const ShadeNetValue *value, size_t index);
const ShadeNetValue *shade_net_value_map_value(const ShadeNetValue *value, size_t index);
const ShadeNetValue *shade_net_value_field(const ShadeNetValue *value, const char *key);

char *shade_net_tuple_to_json(const uint8_t *data, size_t len);
uint8_t *shade_net_tuple_from_json(const char *json, size_t *len, char *error, size_t error_len);
void shade_net_string_free(char *text);
void shade_net_bytes_free(uint8_t *data, size_t len);

#ifdef __cplusplus
}
#endif

#endif
