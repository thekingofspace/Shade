#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "shade_net.h"

static void print_message(const ShadeNetEvent *event) {
    char *json = shade_net_tuple_to_json(event->data, event->data_len);
    printf("message on channel %llu: %s\n", (unsigned long long)event->channel, json ? json : "(malformed)");
    shade_net_string_free(json);
}

static void write_greeting(ShadeNetWriter *writer) {
    shade_net_writer_table(writer, 0);
    shade_net_writer_map(writer, 2);
    shade_net_writer_string(writer, "Name", 4);
    shade_net_writer_string(writer, "CClient", 7);
    shade_net_writer_string(writer, "Language", 8);
    shade_net_writer_string(writer, "C", 1);
    shade_net_writer_end(writer);
}

int main(int argc, char **argv) {
    const char *address = argc > 1 ? argv[1] : "127.0.0.1:7777";
    const char *channel_name = argc > 2 ? argv[2] : "Chat";
    int wanted = argc > 3 ? atoi(argv[3]) : 2;
    char error[512] = {0};

    ShadeNetWriter *writer = shade_net_writer_new();
    write_greeting(writer);
    size_t hello_len = 0;
    const uint8_t *hello = shade_net_writer_bytes(writer, &hello_len);
    ShadeNetClient *client = shade_net_connect(address, hello, hello_len, 5000, error, sizeof error);
    if (!client) {
        fprintf(stderr, "connect failed: %s\n", error);
        shade_net_writer_free(writer);
        return 1;
    }
    printf("connected to %s as client %llu (protocol %u)\n", address, (unsigned long long)shade_net_client_id(client), shade_net_protocol_version());

    int64_t channel = shade_net_open_channel(client, channel_name, 5000, error, sizeof error);
    if (channel < 0) {
        fprintf(stderr, "open channel failed: %s\n", error);
        shade_net_free(client);
        shade_net_writer_free(writer);
        return 1;
    }
    printf("joined channel %s (%lld)\n", channel_name, (long long)channel);

    shade_net_writer_reset(writer);
    shade_net_writer_table(writer, 0);
    shade_net_writer_map(writer, 2);
    shade_net_writer_string(writer, "Score", 5);
    shade_net_writer_number(writer, 10);
    shade_net_writer_string(writer, "Spawn", 5);
    shade_net_writer_vector3(writer, 0, 5, 0);
    shade_net_writer_end(writer);
    size_t packet_len = 0;
    const uint8_t *packet_bytes = shade_net_writer_packet_bytes(writer, &packet_len);
    uint8_t *packet = malloc(packet_len);
    memcpy(packet, packet_bytes, packet_len);

    shade_net_writer_reset(writer);
    shade_net_writer_string(writer, "hello from C", 12);
    shade_net_writer_number(writer, 42);
    shade_net_writer_vector3(writer, 1, 2, 3);
    shade_net_writer_enum_item(writer, "ChannelDirection", 0);
    shade_net_writer_packet(writer, packet, packet_len);
    free(packet);
    size_t len = 0;
    const uint8_t *bytes = shade_net_writer_bytes(writer, &len);
    if (shade_net_send(client, (uint64_t)channel, bytes, len) < 0) {
        fprintf(stderr, "send failed\n");
    }

    int received = 0;
    int idle = 0;
    while (received < wanted && idle < 10) {
        ShadeNetEvent event;
        int result = shade_net_poll(client, &event, 500);
        if (result < 0) {
            break;
        }
        if (result == 0) {
            idle++;
            continue;
        }
        idle = 0;
        switch (event.kind) {
        case SHADE_NET_EVENT_MESSAGE:
            print_message(&event);
            received++;
            break;
        case SHADE_NET_EVENT_CHANNEL_CLOSED:
            printf("channel %llu closed: %s (code %u)\n", (unsigned long long)event.channel, event.text, event.code);
            break;
        case SHADE_NET_EVENT_DISCONNECTED:
            printf("disconnected: %s (code %u)\n", event.text, event.code);
            received = wanted;
            break;
        default:
            break;
        }
        shade_net_event_free(&event);
    }
    printf("ping %.2f ms\n", shade_net_client_ping_ms(client));
    shade_net_close(client, "C client done");
    shade_net_free(client);
    shade_net_writer_free(writer);
    return 0;
}
