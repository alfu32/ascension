#version 330
// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
// The cloud layer (task 222): a unit sphere drawn as a shell round a body, its model matrix the
// body's axes times the layer's radius plus its centre. The vertex position is the direction in
// the body's own frame (+y north), where its climate is mapped.
in vec3 vertexPosition;
uniform mat4 mvp;
uniform mat4 matModel;
out vec3 fragDir;
out vec3 fragWorld;
void main() {
    fragDir = vertexPosition;
    fragWorld = (matModel * vec4(vertexPosition, 1.0)).xyz;
    gl_Position = mvp * vec4(vertexPosition, 1.0);
}
