import ctypes
import json
import os
import sys


class Event(ctypes.Structure):
    _fields_ = [
        ("kind", ctypes.c_uint32),
        ("code", ctypes.c_uint32),
        ("channel", ctypes.c_uint64),
        ("client", ctypes.c_uint64),
        ("data", ctypes.POINTER(ctypes.c_uint8)),
        ("data_len", ctypes.c_size_t),
        ("text", ctypes.c_char_p),
        ("internal", ctypes.c_void_p),
    ]


EVENT_MESSAGE = 6
EVENT_DISCONNECTED = 7


def load(path):
    library = ctypes.CDLL(path)
    library.shade_net_connect.restype = ctypes.c_void_p
    library.shade_net_connect.argtypes = [ctypes.c_char_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.c_uint32, ctypes.c_char_p, ctypes.c_size_t]
    library.shade_net_open_channel.restype = ctypes.c_int64
    library.shade_net_open_channel.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_uint32, ctypes.c_char_p, ctypes.c_size_t]
    library.shade_net_send.argtypes = [ctypes.c_void_p, ctypes.c_uint64, ctypes.c_void_p, ctypes.c_size_t]
    library.shade_net_poll.argtypes = [ctypes.c_void_p, ctypes.POINTER(Event), ctypes.c_uint32]
    library.shade_net_event_free.argtypes = [ctypes.POINTER(Event)]
    library.shade_net_tuple_from_json.restype = ctypes.c_void_p
    library.shade_net_tuple_from_json.argtypes = [ctypes.c_char_p, ctypes.POINTER(ctypes.c_size_t), ctypes.c_char_p, ctypes.c_size_t]
    library.shade_net_tuple_to_json.restype = ctypes.c_void_p
    library.shade_net_tuple_to_json.argtypes = [ctypes.c_void_p, ctypes.c_size_t]
    library.shade_net_string_free.argtypes = [ctypes.c_void_p]
    library.shade_net_bytes_free.argtypes = [ctypes.c_void_p, ctypes.c_size_t]
    library.shade_net_close.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
    library.shade_net_free.argtypes = [ctypes.c_void_p]
    return library


def encode(library, values):
    length = ctypes.c_size_t()
    error = ctypes.create_string_buffer(256)
    data = library.shade_net_tuple_from_json(json.dumps(values).encode(), ctypes.byref(length), error, len(error))
    if not data:
        raise ValueError(error.value.decode())
    return data, length.value


def main():
    library = load(os.environ.get("SHADE_NET_LIBRARY", "libshade_net_c.so"))
    address = sys.argv[1] if len(sys.argv) > 1 else "127.0.0.1:7777"
    channel_name = sys.argv[2] if len(sys.argv) > 2 else "Chat"
    error = ctypes.create_string_buffer(512)
    hello, hello_len = encode(library, [{"Name": "PythonClient"}])
    client = library.shade_net_connect(address.encode(), hello, hello_len, 5000, error, len(error))
    library.shade_net_bytes_free(hello, hello_len)
    if not client:
        sys.exit(f"connect failed: {error.value.decode()}")
    channel = library.shade_net_open_channel(client, channel_name.encode(), 5000, error, len(error))
    if channel < 0:
        sys.exit(f"open channel failed: {error.value.decode()}")
    print(f"joined {channel_name} as channel {channel}")
    payload, payload_len = encode(library, ["hello from Python", 7, {"$Vector3": [1, 2, 3]}, {"Tags": ["a", "b"]}])
    library.shade_net_send(client, channel, payload, payload_len)
    library.shade_net_bytes_free(payload, payload_len)
    event = Event()
    while library.shade_net_poll(client, ctypes.byref(event), 3000) == 1:
        kind = event.kind
        if kind == EVENT_MESSAGE:
            text = library.shade_net_tuple_to_json(event.data, event.data_len)
            print("received", ctypes.string_at(text).decode())
            library.shade_net_string_free(text)
        library.shade_net_event_free(ctypes.byref(event))
        if kind in (EVENT_MESSAGE, EVENT_DISCONNECTED):
            break
    library.shade_net_close(client, b"Python client done")
    library.shade_net_free(client)


if __name__ == "__main__":
    main()
