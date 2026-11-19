#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""Checks the two OpenGL programs of the window on Mesa, with no display and no window.

The window draws the model with two shader programs: the plain preview (`viewer.rs`) and
the colour maps of the inspection (`inspect_gl.rs`). Nobody can see a window on the server,
and a shader that a driver refuses shows only as a note in the legend, so this script asks
the driver instead. It makes an OFFSCREEN OpenGL context through EGL's "surfaceless"
platform (Mesa's software renderer is enough: no X11, no Wayland, no GPU, nothing is shown
and nothing is written), and for the two APIs the window can get (desktop OpenGL core 3.3,
and OpenGL ES 3.x, where it falls back to) it:

  1. compiles and links both programs from the sources in the Rust files, with the `#version`
     line that egui_glow would put in front of them (`#version 140` or `#version 300 es`);
  2. looks up every uniform and attribute that the Rust code asks for (the names are read
     from the Rust files, so a rename in one place and not the other is found);
  3. draws a triangle with the plain program into a small framebuffer, with the same buffer
     layout and calls as `GlMesh` in `viewer.rs`, and compares the pixel with what the Rust
     code says it must be: the model in the colour of each look (`model` of the two palettes
     of `theme.rs`), in a colour that a person chose in Settings > Model colour (any `#RRGGBB`,
     the bytes divided by 255 as `Rgb::unit` gives them), and a surface seen from behind,
     which stays orange (`BACK_COLOR`) whatever the colour of the model;
  4. draws a triangle with the colour-map program into a small framebuffer, with the same
     buffer layout and calls as `inspect_gl.rs`, and compares four kinds of pixel with what
     the Rust code says they must be: the deviation ramp (`RAMP` of `inspect.rs`, levels 0 to
     255), the colour of a kind of face, a face dimmed towards the stage (`DIMMED`), and a
     surface seen from behind (orange). It is a test of the GLSL and of the GL calls, not
     a picture of the window.

It cannot say how a real GPU or driver (NVIDIA, AMD, Intel on Windows) behaves: Mesa is
lenient in some places and strict in others, and the window has never been run on a screen.

Usage (any Linux with Mesa's EGL; Python 3.6 or later, standard library only):

    python3 scripts/check_shaders.py [--src DIR] [--require]

Exit status: 0 when every check that could run passed, or when nothing could run (no
`libEGL.so.1`, no surfaceless platform: it says SKIPPED and why); 1 when a check failed;
2 with `--require` when it had to skip. Mesa prints a warning about `/dev/dri/card0` when
the user may not open it: it is harmless. Run it with `nice` on a shared machine.
"""

import argparse
import ctypes as C
import math
import os
import re
import struct
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# EGL and OpenGL constants (the few that are used).
EGL_PLATFORM_SURFACELESS_MESA = 0x31DD
EGL_RENDERABLE_TYPE, EGL_SURFACE_TYPE, EGL_NONE = 0x3040, 0x3033, 0x3038
EGL_OPENGL_BIT, EGL_OPENGL_ES3_BIT, EGL_PBUFFER_BIT = 0x0008, 0x0040, 0x0001
EGL_OPENGL_API, EGL_OPENGL_ES_API = 0x30A2, 0x30A0
EGL_CONTEXT_MAJOR_VERSION, EGL_CONTEXT_MINOR_VERSION = 0x3098, 0x30FB
EGL_CONTEXT_OPENGL_PROFILE_MASK, EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT = 0x30FD, 0x0001
GL_VERSION, GL_RENDERER, GL_GLSL_VERSION = 0x1F02, 0x1F01, 0x8B8C
GL_VERTEX_SHADER, GL_FRAGMENT_SHADER = 0x8B31, 0x8B30
GL_COMPILE_STATUS, GL_LINK_STATUS = 0x8B81, 0x8B82
GL_ARRAY_BUFFER, GL_ELEMENT_ARRAY_BUFFER, GL_STATIC_DRAW = 0x8892, 0x8893, 0x88E4
GL_FLOAT, GL_UNSIGNED_BYTE, GL_UNSIGNED_INT, GL_TRIANGLES = 0x1406, 0x1401, 0x1405, 0x0004
GL_FRAMEBUFFER, GL_RENDERBUFFER = 0x8D40, 0x8D41
GL_COLOR_ATTACHMENT0, GL_DEPTH_ATTACHMENT = 0x8CE0, 0x8D00
GL_RGBA8, GL_DEPTH_COMPONENT24, GL_RGBA = 0x8058, 0x81A6, 0x1908
GL_COLOR_BUFFER_BIT, GL_DEPTH_BUFFER_BIT, GL_DEPTH_TEST, GL_CCW = 0x4000, 0x0100, 0x0B71, 0x0901

TOLERANCE = 0.012  # of one channel: the framebuffer has 8 bits, the lighting a few roundings
# The light of the fragment shaders, which both have the same, and a triangle facing the viewer in
# the xy plane (the normal is (0, 0, 1)): the colour is multiplied by 0.30 + 0.70 * diffuse.
LIGHT_DIRECTION = (-0.35, 0.45, 0.82)
LIGHT = 0.30 + 0.70 * (0.82 / math.sqrt(sum(c * c for c in LIGHT_DIRECTION)))


class Skip(Exception):
    """Something this machine does not have (not a failure of the shaders)."""


def rust_text(src, name):
    with open(os.path.join(src, name), encoding="utf-8") as handle:
        return handle.read()


def shader_sources(text):
    """The two shader sources of a Rust file: `const VERTEX_SHADER: &str = r#"..."#;`."""
    found = {}
    for name in ("VERTEX_SHADER", "FRAGMENT_SHADER"):
        match = re.search(r'const %s: &str = r#"(.*?)"#;' % name, text, re.S)
        if not match:
            raise SystemExit("check_shaders: no %s in the Rust file" % name)
        found[name] = match.group(1)
    return found


def names_asked(text):
    """The uniforms and the attributes (with their places) that the Rust code asks for."""
    uniforms = re.findall(r'get_uniform_location\(\s*program,\s*"([^"]+)"', text)
    attributes = [(name, int(place)) for place, name in
                  re.findall(r'bind_attrib_location\(\s*program,\s*(\d+),\s*"([^"]+)"', text)]
    return uniforms, attributes


class Gl:
    """An offscreen context of one API and the entry points that are used."""

    def __init__(self, egl, display, api):
        self.api = api
        bit, bind = (EGL_OPENGL_BIT, EGL_OPENGL_API) if api == "gl" else (EGL_OPENGL_ES3_BIT, EGL_OPENGL_ES_API)
        if not egl.eglBindAPI(bind):
            raise Skip("eglBindAPI refused %s" % api)
        wanted = (C.c_int * 5)(EGL_RENDERABLE_TYPE, bit, EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_NONE)
        config, count = C.c_void_p(), C.c_int()
        if not egl.eglChooseConfig(display, wanted, C.byref(config), 1, C.byref(count)) or not count.value:
            raise Skip("no EGL configuration for %s" % api)
        if api == "gl":
            attributes = [EGL_CONTEXT_MAJOR_VERSION, 3, EGL_CONTEXT_MINOR_VERSION, 3,
                          EGL_CONTEXT_OPENGL_PROFILE_MASK, EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT, EGL_NONE]
        else:
            attributes = [EGL_CONTEXT_MAJOR_VERSION, 3, EGL_CONTEXT_MINOR_VERSION, 0, EGL_NONE]
        context = egl.eglCreateContext(display, config, None, (C.c_int * len(attributes))(*attributes))
        if not context or not egl.eglMakeCurrent(display, None, None, context):
            raise Skip("no %s context (needs OpenGL 3.3 core / ES 3.0)" % api)
        self._egl = egl
        u, i, f, p, v = C.c_uint, C.c_int, C.c_float, C.c_void_p, None
        sig = {
            "glGetString": (C.c_char_p, u), "glCreateShader": (u, u),
            "glShaderSource": (v, u, i, C.POINTER(C.c_char_p), C.POINTER(i)),
            "glCompileShader": (v, u), "glGetShaderiv": (v, u, u, C.POINTER(i)),
            "glGetShaderInfoLog": (v, u, i, C.POINTER(i), C.c_char_p),
            "glCreateProgram": (u,), "glAttachShader": (v, u, u),
            "glBindAttribLocation": (v, u, u, C.c_char_p), "glLinkProgram": (v, u),
            "glGetProgramiv": (v, u, u, C.POINTER(i)),
            "glGetProgramInfoLog": (v, u, i, C.POINTER(i), C.c_char_p),
            "glUseProgram": (v, u), "glGetUniformLocation": (i, u, C.c_char_p),
            "glGetAttribLocation": (i, u, C.c_char_p),
            "glUniformMatrix4fv": (v, i, i, C.c_ubyte, C.POINTER(f)),
            "glUniform3f": (v, i, f, f, f), "glUniform3fv": (v, i, i, C.POINTER(f)), "glUniform1f": (v, i, f),
            "glGenBuffers": (v, i, C.POINTER(u)), "glBindBuffer": (v, u, u),
            "glBufferData": (v, u, C.c_ssize_t, p, u),
            "glGenVertexArrays": (v, i, C.POINTER(u)), "glBindVertexArray": (v, u),
            "glEnableVertexAttribArray": (v, u),
            "glVertexAttribPointer": (v, u, i, u, C.c_ubyte, i, p), "glDrawArrays": (v, u, i, i),
            "glDrawElements": (v, u, i, u, p),
            "glGenFramebuffers": (v, i, C.POINTER(u)), "glBindFramebuffer": (v, u, u),
            "glGenRenderbuffers": (v, i, C.POINTER(u)), "glBindRenderbuffer": (v, u, u),
            "glRenderbufferStorage": (v, u, u, i, i), "glFramebufferRenderbuffer": (v, u, u, u, u),
            "glViewport": (v, i, i, i, i), "glClearColor": (v, f, f, f, f), "glClear": (v, u),
            "glEnable": (v, u), "glFrontFace": (v, u), "glReadPixels": (v, i, i, i, i, u, u, p),
            "glGetError": (u,),
        }
        for name, (result, *arguments) in sig.items():
            address = egl.eglGetProcAddress(name.encode())
            if not address:
                raise Skip("the driver has no %s" % name)
            setattr(self, name, C.CFUNCTYPE(result, *arguments)(address))

    def describe(self):
        return "%s | %s | GLSL %s" % (self.glGetString(GL_VERSION).decode(),
                                      self.glGetString(GL_RENDERER).decode(),
                                      self.glGetString(GL_GLSL_VERSION).decode())

    def declaration(self):
        """The `#version` line egui_glow puts in front of the shaders for this context."""
        return "#version 300 es\n" if "ES" in self.glGetString(GL_GLSL_VERSION).decode() else "#version 140\n"

    def program(self, sources, attributes):
        """Compiles and links; returns (program, [problems])."""
        problems, program = [], self.glCreateProgram()
        for kind, key in ((GL_VERTEX_SHADER, "VERTEX_SHADER"), (GL_FRAGMENT_SHADER, "FRAGMENT_SHADER")):
            shader = self.glCreateShader(kind)
            text = (C.c_char_p * 1)((self.declaration() + sources[key]).encode())
            self.glShaderSource(shader, 1, text, None)
            self.glCompileShader(shader)
            status, log = C.c_int(), C.create_string_buffer(8192)
            self.glGetShaderiv(shader, GL_COMPILE_STATUS, C.byref(status))
            self.glGetShaderInfoLog(shader, 8192, None, log)
            if not status.value:
                problems.append("%s does not compile: %s" % (key, log.value.decode().strip()))
            self.glAttachShader(program, shader)
        for name, place in attributes:
            self.glBindAttribLocation(program, place, name.encode())
        self.glLinkProgram(program)
        status, log = C.c_int(), C.create_string_buffer(8192)
        self.glGetProgramiv(program, GL_LINK_STATUS, C.byref(status))
        self.glGetProgramInfoLog(program, 8192, None, log)
        if not status.value:
            problems.append("the program does not link: %s" % log.value.decode().strip())
        return program, problems


def open_egl():
    os.environ.setdefault("EGL_PLATFORM", "surfaceless")
    os.environ.setdefault("LP_NUM_THREADS", "1")  # Mesa's software renderer: be gentle
    try:
        egl = C.CDLL("libEGL.so.1")
    except OSError as problem:
        raise Skip("libEGL.so.1 is not installed (%s)" % problem)
    egl.eglGetProcAddress.restype = C.c_void_p
    egl.eglGetProcAddress.argtypes = [C.c_char_p]
    egl.eglGetPlatformDisplay.restype = C.c_void_p
    egl.eglGetPlatformDisplay.argtypes = [C.c_uint, C.c_void_p, C.c_void_p]
    egl.eglInitialize.argtypes = [C.c_void_p, C.POINTER(C.c_int), C.POINTER(C.c_int)]
    egl.eglBindAPI.argtypes = [C.c_uint]
    egl.eglChooseConfig.argtypes = [C.c_void_p, C.POINTER(C.c_int), C.POINTER(C.c_void_p), C.c_int, C.POINTER(C.c_int)]
    egl.eglCreateContext.restype = C.c_void_p
    egl.eglCreateContext.argtypes = [C.c_void_p, C.c_void_p, C.c_void_p, C.POINTER(C.c_int)]
    egl.eglMakeCurrent.argtypes = [C.c_void_p, C.c_void_p, C.c_void_p, C.c_void_p]
    display = egl.eglGetPlatformDisplay(EGL_PLATFORM_SURFACELESS_MESA, None, None)
    major, minor = C.c_int(), C.c_int()
    if not display or not egl.eglInitialize(display, C.byref(major), C.byref(minor)):
        raise Skip("no EGL surfaceless platform (Mesa 21 or later has one)")
    return egl, display


class Report:
    def __init__(self):
        self.failures = 0
        self.checks = 0

    def check(self, ok, what, detail=""):
        self.checks += 1
        if not ok:
            self.failures += 1
        print("%-5s %s%s" % ("ok" if ok else "FAIL", what, ("  " + detail) if detail else ""))


def colours(values):
    return "[%s]" % ", ".join("%.3f" % value for value in values)


def ramp(stops, t):
    """The colour of the ramp at `t`: the sum `ramp()` of inspect.rs and the shader both do."""
    x = min(max(t, 0.0), 1.0) * (len(stops) - 1)
    i = min(int(x), len(stops) - 2)
    return [stops[i][k] + (stops[i + 1][k] - stops[i][k]) * (x - i) for k in range(3)]


def close(got, want):
    return max(abs(a - b) for a, b in zip(got, want)) < TOLERANCE


def covering_triangle(flip):
    """The three corners of a triangle that covers the whole framebuffer; `flip` winds it the
    other way round, so that it is seen from behind."""
    triangle = [(-1.0, -1.0, 0.0), (3.0, -1.0, 0.0), (-1.0, 3.0, 0.0)]
    if flip:
        triangle = [triangle[0], triangle[2], triangle[1]]
    return b"".join(struct.pack("<3f", *corner) for corner in triangle)


def target(gl, size):
    """A framebuffer of `size` x `size` pixels with a colour and a depth buffer, made current."""
    framebuffer, colour_buffer, depth_buffer = C.c_uint(), C.c_uint(), C.c_uint()
    gl.glGenFramebuffers(1, C.byref(framebuffer))
    gl.glBindFramebuffer(GL_FRAMEBUFFER, framebuffer.value)
    gl.glGenRenderbuffers(1, C.byref(colour_buffer))
    gl.glBindRenderbuffer(GL_RENDERBUFFER, colour_buffer.value)
    gl.glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, size, size)
    gl.glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, colour_buffer.value)
    gl.glGenRenderbuffers(1, C.byref(depth_buffer))
    gl.glBindRenderbuffer(GL_RENDERBUFFER, depth_buffer.value)
    gl.glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT24, size, size)
    gl.glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, depth_buffer.value)
    gl.glViewport(0, 0, size, size)


def middle_pixel(gl, size):
    """The colour (three numbers from 0 to 1) of the middle pixel of the framebuffer."""
    pixel = (C.c_ubyte * 4)()
    gl.glReadPixels(size // 2, size // 2, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, pixel)
    return [value / 255.0 for value in pixel[:3]]


def draw_plain(gl, program, front, back, flip=False):
    """One triangle that covers a 16 x 16 framebuffer, with the layout and the calls of
    `GlMesh::upload` and `GlMesh::paint` (positions at attribute 0, 32-bit indices, one
    `glDrawElements`, `u_front` and `u_back` set as the window sets them); returns the colour
    of the middle pixel."""
    size = 16
    target(gl, size)
    positions, indices = covering_triangle(flip), struct.pack("<3I", 0, 1, 2)
    vertex_buffer, index_buffer, vertex_array = C.c_uint(), C.c_uint(), C.c_uint()
    gl.glGenVertexArrays(1, C.byref(vertex_array))
    gl.glBindVertexArray(vertex_array.value)
    gl.glGenBuffers(1, C.byref(vertex_buffer))
    gl.glBindBuffer(GL_ARRAY_BUFFER, vertex_buffer.value)
    gl.glBufferData(GL_ARRAY_BUFFER, len(positions), positions, GL_STATIC_DRAW)
    gl.glEnableVertexAttribArray(0)
    gl.glVertexAttribPointer(0, 3, GL_FLOAT, 0, 12, None)
    gl.glGenBuffers(1, C.byref(index_buffer))
    gl.glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, index_buffer.value)  # stored in the vertex array
    gl.glBufferData(GL_ELEMENT_ARRAY_BUFFER, len(indices), indices, GL_STATIC_DRAW)
    gl.glBindVertexArray(0)

    gl.glEnable(GL_DEPTH_TEST)
    gl.glFrontFace(GL_CCW)
    gl.glClearColor(0, 0, 0, 1)
    gl.glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT)
    gl.glUseProgram(program)
    identity = (C.c_float * 16)(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1)
    gl.glUniformMatrix4fv(gl.glGetUniformLocation(program, b"u_view"), 1, 0, identity)
    gl.glUniformMatrix4fv(gl.glGetUniformLocation(program, b"u_proj"), 1, 0, identity)
    gl.glUniform3f(gl.glGetUniformLocation(program, b"u_front"), *front)
    gl.glUniform3f(gl.glGetUniformLocation(program, b"u_back"), *back)
    gl.glBindVertexArray(vertex_array.value)
    gl.glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_INT, None)
    return middle_pixel(gl, size)


def draw(gl, program, colour, ramp_stops, ramp_on, fade=0.0, fade_to=(0.2, 0.3, 0.4),
         back=(0.95, 0.55, 0.25), flip=False):
    """One triangle that covers a 16 x 16 framebuffer, with the layout and the calls of
    `MapMesh::upload` and `MapMesh::paint`; returns the colour of the middle pixel."""
    size = 16
    target(gl, size)

    positions = covering_triangle(flip)
    colours = bytes(colour) * 3
    position_buffer, colour_vbo, vertex_array = C.c_uint(), C.c_uint(), C.c_uint()
    gl.glGenBuffers(1, C.byref(position_buffer))
    gl.glBindBuffer(GL_ARRAY_BUFFER, position_buffer.value)
    gl.glBufferData(GL_ARRAY_BUFFER, len(positions), positions, GL_STATIC_DRAW)
    gl.glGenBuffers(1, C.byref(colour_vbo))
    gl.glBindBuffer(GL_ARRAY_BUFFER, colour_vbo.value)
    gl.glBufferData(GL_ARRAY_BUFFER, len(colours), colours, GL_STATIC_DRAW)
    gl.glGenVertexArrays(1, C.byref(vertex_array))
    gl.glBindVertexArray(vertex_array.value)
    gl.glBindBuffer(GL_ARRAY_BUFFER, position_buffer.value)
    gl.glEnableVertexAttribArray(0)
    gl.glVertexAttribPointer(0, 3, GL_FLOAT, 0, 12, None)
    gl.glBindBuffer(GL_ARRAY_BUFFER, colour_vbo.value)
    gl.glEnableVertexAttribArray(1)
    gl.glVertexAttribPointer(1, 4, GL_UNSIGNED_BYTE, 1, 4, None)  # normalised, as in the Rust

    gl.glEnable(GL_DEPTH_TEST)
    gl.glFrontFace(GL_CCW)
    gl.glClearColor(0, 0, 0, 1)
    gl.glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT)
    gl.glUseProgram(program)
    identity = (C.c_float * 16)(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1)
    gl.glUniformMatrix4fv(gl.glGetUniformLocation(program, b"u_view"), 1, 0, identity)
    gl.glUniformMatrix4fv(gl.glGetUniformLocation(program, b"u_proj"), 1, 0, identity)
    gl.glUniform3f(gl.glGetUniformLocation(program, b"u_back"), *back)
    gl.glUniform3f(gl.glGetUniformLocation(program, b"u_fade_to"), *fade_to)
    flat = [value for stop in ramp_stops for value in stop]
    place = gl.glGetUniformLocation(program, b"u_ramp[0]")
    if place < 0:
        place = gl.glGetUniformLocation(program, b"u_ramp")
    gl.glUniform3fv(place, len(ramp_stops), (C.c_float * len(flat))(*flat))
    gl.glUniform1f(gl.glGetUniformLocation(program, b"u_ramp_on"), 1.0 if ramp_on else 0.0)
    gl.glUniform1f(gl.glGetUniformLocation(program, b"u_fade"), fade)
    gl.glDrawArrays(GL_TRIANGLES, 0, 3)
    return middle_pixel(gl, size)


def floats(text):
    return [float(x) for x in text.split(",")]


def check_plain(gl, program, src, report):
    """The plain program of `viewer.rs`: what `u_front` is, the model has, whatever colour it is
    (that of a look or one that a person chose), and a surface seen from behind is `u_back`, which
    is not the colour of the model. The numbers come from the Rust files."""
    back = re.search(r"const BACK_COLOR: \[f32; 3\] = \[([0-9., ]+)\];", rust_text(src, "viewer.rs"))
    theme = rust_text(src, "theme.rs")
    looks = {name: re.search(r"static %s: Palette = Palette \{.*?\n    model: \[([0-9., ]+)\]," % name.upper(),
                             theme, re.S) for name in ("dark", "light")}
    if not back or not all(looks.values()):
        report.check(False, "viewer.rs / theme.rs: BACK_COLOR and the model colour of each look are found")
        return
    back = floats(back.group(1))
    for name, found in looks.items():
        front = floats(found.group(1))
        got = draw_plain(gl, program, front, back)
        want = [c * LIGHT for c in front]
        report.check(close(got, want), "the model of the %s look has the colour of its palette" % name,
                     "got %s want %s" % (colours(got), colours(want)))
    # What a person may choose: the bytes of `#RRGGBB` divided by 255 (`Rgb::unit` of model_colour.rs).
    for chosen in ("#3D6CF0", "#FF8800", "#00B050", "#FFFFFF", "#000000", "#F95FA3"):
        front = [int(chosen[i:i + 2], 16) / 255.0 for i in (1, 3, 5)]
        got = draw_plain(gl, program, front, back)
        want = [c * LIGHT for c in front]
        report.check(close(got, want), "the model in the chosen colour %s has that colour" % chosen,
                     "got %s want %s" % (colours(got), colours(want)))
        got = draw_plain(gl, program, front, back, flip=True)
        want = [c * LIGHT for c in back]
        report.check(close(got, want), "a surface of that model seen from behind is still orange",
                     "got %s want %s" % (colours(got), colours(want)))


def check_api(egl, display, api, src, report):
    gl = Gl(egl, display, api)
    label = "OpenGL core 3.3" if api == "gl" else "OpenGL ES 3.x"
    print("-- %s: %s" % (label, gl.describe()))
    print("   declaration: %s" % gl.declaration().strip())

    programs = {}
    for file_name in ("viewer.rs", "inspect_gl.rs"):
        text = rust_text(src, file_name)
        uniforms, attributes = names_asked(text)
        program, problems = gl.program(shader_sources(text), attributes)
        report.check(not problems, "%s: the program compiles and links" % file_name, "; ".join(problems))
        programs[file_name] = program
        if problems:
            continue
        for name in uniforms:
            report.check(gl.glGetUniformLocation(program, name.encode()) >= 0,
                         "%s: uniform %s is there" % (file_name, name))
        for name, place in attributes:
            report.check(gl.glGetAttribLocation(program, name.encode()) == place,
                         "%s: attribute %s is at %d" % (file_name, name, place))

    plain = programs.get("viewer.rs")
    if plain is not None and gl.glGetUniformLocation(plain, b"u_view") >= 0:
        check_plain(gl, plain, src, report)

    maps = rust_text(src, "inspect_gl.rs")
    if programs.get("inspect_gl.rs") is None or gl.glGetUniformLocation(programs["inspect_gl.rs"], b"u_view") < 0:
        return
    stops_text = re.search(r"pub const RAMP: \[\[f32; 3\]; 5\] = \[(.*?)\];", rust_text(src, "inspect.rs"), re.S)
    dimmed = re.search(r"const DIMMED: f32 = ([0-9.]+);", maps)
    plane = re.search(r"FaceKind::Plane => \[(\d+), (\d+), (\d+)\]", rust_text(src, "inspect.rs"))
    if not (stops_text and dimmed and plane):
        report.check(False, "inspect.rs / inspect_gl.rs: RAMP, DIMMED and the colour of a plane are found")
        return
    stops = [[float(x) for x in row.split(",")] for row in re.findall(r"\[([^\]]*)\]", stops_text.group(1))]
    dimmed = float(dimmed.group(1))
    plane = tuple(int(x) for x in plane.groups())
    program = programs["inspect_gl.rs"]

    light = LIGHT

    for level in (0, 64, 128, 192, 255):
        got = draw(gl, program, (level, 0, 0, 255), stops, True)
        want = [c * light for c in ramp(stops, level / 255.0)]
        report.check(close(got, want), "deviation level %3d has the colour of the ramp" % level,
                     "got %s want %s" % (colours(got), colours(want)))
    got = draw(gl, program, plane + (255,), stops, False)
    want = [c / 255.0 * light for c in plane]
    report.check(close(got, want), "a flat face has its colour",
                 "got %s want %s" % (colours(got), colours(want)))
    fade_to = (0.2, 0.3, 0.4)
    got = draw(gl, program, plane + (255,), stops, False, fade=dimmed, fade_to=fade_to)
    want = [(c / 255.0 * (1 - dimmed) + f * dimmed) * light for c, f in zip(plane, fade_to)]
    report.check(close(got, want), "a face that is not selected is dimmed towards the stage",
                 "got %s want %s" % (colours(got), colours(want)))
    got = draw(gl, program, plane + (255,), stops, False, flip=True)
    want = [c * light for c in (0.95, 0.55, 0.25)]
    report.check(close(got, want), "a surface seen from behind is orange",
                 "got %s want %s" % (colours(got), colours(want)))
    report.check(gl.glGetError() == 0, "the driver reported no OpenGL error")


def main():
    parser = argparse.ArgumentParser(description="Compile, link and draw the shaders of the window on Mesa, with no display.")
    parser.add_argument("--src", default=os.path.join(ROOT, "crates", "solidify-gui", "src"),
                        help="the folder of the window's Rust sources (default: this repository's)")
    parser.add_argument("--require", action="store_true", help="exit with 2 instead of 0 when nothing could be checked")
    arguments = parser.parse_args()

    report, skipped = Report(), []
    try:
        egl, display = open_egl()
    except Skip as why:
        print("SKIPPED: %s" % why)
        return 2 if arguments.require else 0
    for api in ("gl", "es"):
        try:
            check_api(egl, display, api, arguments.src, report)
        except Skip as why:
            skipped.append("%s: %s" % (api, why))
            print("-- %s skipped: %s" % (api, why))
    if not report.checks:
        print("SKIPPED: no OpenGL context could be made (%s)" % "; ".join(skipped))
        return 2 if arguments.require else 0
    print("%d checks, %d failed%s" % (report.checks, report.failures, " (skipped: %s)" % "; ".join(skipped) if skipped else ""))
    return 1 if report.failures else 0


if __name__ == "__main__":
    sys.exit(main())
