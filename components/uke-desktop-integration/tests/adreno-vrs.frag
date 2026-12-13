#version 450
// SPDX-License-Identifier: MIT
layout(set=0, binding=0, std430) buffer Result { uint invocations; };
layout(location=0) out vec4 pixel;
void main() {
    atomicAdd(invocations, 1);
    pixel = vec4(1.0, 0.0, 0.0, 1.0);
}
