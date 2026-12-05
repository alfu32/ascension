#version 330
// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
// The sea: a sphere at sea level on a planet, the plane y = 0 on a flat map; and the rivers of
// a planet just above their beds. A planet's water carries its flow in the normal: the way and
// speed (tiles a second) its ripples drift, zero on the sea.
in vec3 vertexPosition;
in vec3 vertexNormal;
in vec4 vertexColor;
uniform mat4 mvp;
out vec4 fragColor;
out vec3 fragPosition;
out vec3 fragFlow;
void main() {
    fragColor = vertexColor;
    fragPosition = vertexPosition;
    fragFlow = vertexNormal;
    gl_Position = mvp * vec4(vertexPosition, 1.0);
}
