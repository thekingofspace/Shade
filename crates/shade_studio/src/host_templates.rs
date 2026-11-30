pub fn library_source(uses: &str, keys: &str, server: bool) -> String {
    let run = if server {
        "let arguments = unsafe { shade_core::host::arguments(argc, argv) };\n        shade_server::run_hosted(FIRST, SECOND, folder, arguments)"
    } else {
        "let _ = (argc, argv);\n        shade_player::run_hosted(FIRST, SECOND, folder)"
    };
    format!(
        r#"use std::ffi::{{c_char, c_void}};

{uses}
{keys}
#[unsafe(no_mangle)]
pub extern "C" fn shade_version() -> *const c_char {{
    shade_core::host::version()
}}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_set_callback(callback: Option<shade_core::host::Callback>, user: *mut c_void) {{
    unsafe {{ shade_core::host::set_callback(callback, user) }}
}}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_send(topic: *const c_char, json: *const c_char) -> i32 {{
    unsafe {{ shade_core::host::send(topic, json) }}
}}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_reply(id: u64, json: *const c_char, failed: i32) -> i32 {{
    unsafe {{ shade_core::host::reply(id, json, failed) }}
}}

#[unsafe(no_mangle)]
pub extern "C" fn shade_stop() {{
    shade_core::host::stop()
}}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_run(folder: *const c_char, argc: i32, argv: *const *const c_char) -> i32 {{
    let folder = unsafe {{ shade_core::host::folder(folder) }};
    std::panic::catch_unwind(move || {{
        {run}
    }})
    .unwrap_or(-1)
}}
"#
    )
}

pub const HEADER: &str = r#"#ifndef SHADE_H
#define SHADE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define SHADE_MESSAGE 0
#define SHADE_INVOKE 1

typedef void (*ShadeCallback)(int32_t kind, uint64_t id, const char *topic, const char *json, void *user);

const char *shade_version(void);
void shade_set_callback(ShadeCallback callback, void *user);
int32_t shade_send(const char *topic, const char *json);
int32_t shade_reply(uint64_t id, const char *json, int32_t failed);
void shade_stop(void);
int32_t shade_run(const char *folder, int32_t argc, const char *const *argv);

#ifdef __cplusplus
}
#endif

#endif
"#;

pub fn csharp(library: &str, data: &str) -> String {
    format!(
        r#"using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class Shade
{{
    public const string Library = "{library}";
    public const int Message = 0;
    public const int Invoke = 1;

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    public delegate void Callback(int kind, ulong id, IntPtr topic, IntPtr json, IntPtr user);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr shade_version();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern void shade_set_callback(Callback callback, IntPtr user);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern int shade_send(byte[] topic, byte[] json);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern int shade_reply(ulong id, byte[] json, int failed);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern void shade_stop();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern int shade_run(byte[] folder, int argc, IntPtr[] argv);

    public static byte[] Text(string value) => Encoding.UTF8.GetBytes(value + "\0");

    public static int Send(string topic, string json) => shade_send(Text(topic), Text(json));
}}

public static class Program
{{
    static Shade.Callback callback;

    public static int Main(string[] args)
    {{
        Console.WriteLine(Marshal.PtrToStringUTF8(Shade.shade_version()));
        callback = OnGameMessage;
        Shade.shade_set_callback(callback, IntPtr.Zero);
        var input = new Thread(ReadConsole) {{ IsBackground = true }};
        input.Start();
        string folder = Path.Combine(AppContext.BaseDirectory, "{data}");
        return Shade.shade_run(Shade.Text(folder), 0, null);
    }}

    static void OnGameMessage(int kind, ulong id, IntPtr topicPointer, IntPtr jsonPointer, IntPtr user)
    {{
        string topic = Marshal.PtrToStringUTF8(topicPointer);
        string json = Marshal.PtrToStringUTF8(jsonPointer);
        if (kind == Shade.Invoke)
        {{
            Shade.shade_reply(id, Shade.Text(Answer(topic, json)), 0);
            return;
        }}
        Console.WriteLine($"game -> host [{{topic}}] {{json}}");
    }}

    static string Answer(string topic, string json) => topic switch
    {{
        "time" => $"\"{{DateTime.UtcNow:O}}\"",
        "echo" => json,
        _ => "null",
    }};

    static void ReadConsole()
    {{
        string line;
        while ((line = Console.ReadLine()) != null)
        {{
            if (line == "quit")
            {{
                Shade.shade_stop();
                return;
            }}
            Shade.Send("console", System.Text.Json.JsonSerializer.Serialize(line));
        }}
    }}
}}
"#
    )
}

pub fn python(library: &str, data: &str) -> String {
    format!(
        r#"import ctypes
import json
import os
import sys
import threading
from datetime import datetime, timezone

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
NAME = "{library}.dll" if os.name == "nt" else "lib{library}.so"
MESSAGE, INVOKE = 0, 1

shade = ctypes.CDLL(os.path.join(ROOT, NAME))
CALLBACK = ctypes.CFUNCTYPE(None, ctypes.c_int32, ctypes.c_uint64, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_void_p)
shade.shade_version.restype = ctypes.c_char_p
shade.shade_set_callback.argtypes = [CALLBACK, ctypes.c_void_p]
shade.shade_send.argtypes = [ctypes.c_char_p, ctypes.c_char_p]
shade.shade_send.restype = ctypes.c_int32
shade.shade_reply.argtypes = [ctypes.c_uint64, ctypes.c_char_p, ctypes.c_int32]
shade.shade_reply.restype = ctypes.c_int32
shade.shade_run.argtypes = [ctypes.c_char_p, ctypes.c_int32, ctypes.POINTER(ctypes.c_char_p)]
shade.shade_run.restype = ctypes.c_int32


def send(topic, value):
    return shade.shade_send(topic.encode(), json.dumps(value).encode())


def answer(topic, value):
    if topic == "time":
        return datetime.now(timezone.utc).isoformat()
    if topic == "echo":
        return value
    return None


def on_game_message(kind, call_id, topic, payload, user):
    topic = topic.decode()
    value = json.loads(payload.decode())
    if kind == INVOKE:
        shade.shade_reply(call_id, json.dumps(answer(topic, value)).encode(), 0)
        return
    print(f"game -> host [{{topic}}] {{value}}", flush=True)


def read_console():
    for line in sys.stdin:
        line = line.rstrip("\n")
        if line == "quit":
            shade.shade_stop()
            return
        send("console", line)


handler = CALLBACK(on_game_message)
shade.shade_set_callback(handler, None)
print(shade.shade_version().decode())
threading.Thread(target=read_console, daemon=True).start()
sys.exit(shade.shade_run(os.path.join(ROOT, "{data}").encode(), 0, None))
"#
    )
}

pub fn javascript(library: &str, data: &str) -> String {
    format!(
        r#"import koffi from "koffi";
import path from "node:path";
import readline from "node:readline";
import {{ fileURLToPath }} from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.dirname(here);
const name = process.platform === "win32" ? "{library}.dll" : "lib{library}.so";
const MESSAGE = 0;
const INVOKE = 1;

const shade = koffi.load(path.join(root, name));
const ShadeCallback = koffi.proto("void ShadeCallback(int32_t kind, uint64_t id, const char *topic, const char *json, void *user)");
const shadeVersion = shade.func("const char *shade_version(void)");
const shadeSetCallback = shade.func("void shade_set_callback(ShadeCallback *callback, void *user)");
const shadeSend = shade.func("int32_t shade_send(const char *topic, const char *json)");
const shadeReply = shade.func("int32_t shade_reply(uint64_t id, const char *json, int32_t failed)");
const shadeStop = shade.func("void shade_stop(void)");
const shadeRun = shade.func("int32_t shade_run(const char *folder, int32_t argc, const char **argv)");

export function send(topic, value) {{
  return shadeSend(topic, JSON.stringify(value ?? null));
}}

function answer(topic, value) {{
  if (topic === "time") return new Date().toISOString();
  if (topic === "echo") return value;
  return null;
}}

const callback = koffi.register((kind, id, topic, json) => {{
  const value = JSON.parse(json);
  if (kind === INVOKE) {{
    shadeReply(id, JSON.stringify(answer(topic, value) ?? null), 0);
    return;
  }}
  console.log(`game -> host [${{topic}}]`, value);
}}, koffi.pointer(ShadeCallback));

shadeSetCallback(callback, null);
console.log(shadeVersion());

readline.createInterface({{ input: process.stdin }}).on("line", (line) => {{
  if (line === "quit") {{
    shadeStop();
    return;
  }}
  send("console", line);
}});

shadeRun.async(path.join(root, "{data}"), 0, null, (error, code) => {{
  koffi.unregister(callback);
  process.exit(error ? 1 : code);
}});
"#
    )
}
