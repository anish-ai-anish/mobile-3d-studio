#include "native_renderer.h"

#include <GLES3/gl3.h>
#include <jni.h>
#include <android/log.h>

#include <algorithm>
#include <chrono>
#include <cstdint>
#include <cmath>
#include <string>
#include <vector>

extern "C" {
struct RustMesh;
RustMesh* studio_mesh_new_sphere(std::uint32_t segments, std::uint32_t rings);
void studio_mesh_destroy(RustMesh* mesh);
std::size_t studio_mesh_vertex_count(const RustMesh* mesh);
std::size_t studio_mesh_index_count(const RustMesh* mesh);
std::size_t studio_mesh_copy_positions(const RustMesh* mesh, float* out, std::size_t capacity);
std::size_t studio_mesh_copy_indices(const RustMesh* mesh, std::uint32_t* out, std::size_t capacity);
}

namespace {
constexpr char kTag[] = "Mobile3DStudio";

GLuint gProgram = 0;
GLuint gVao = 0;
GLuint gVbo = 0;
GLuint gEbo = 0;
GLint gAspectLocation = -1;
GLint gSpinLocation = -1;
GLint gYawLocation = -1;
GLint gPitchLocation = -1;
GLint gZoomLocation = -1;
GLint gPanLocation = -1;
GLsizei gIndexCount = 0;
int gWidth = 1;
int gHeight = 1;

// interactive camera (shared with UI thread; values are simple floats)
volatile float gYaw = 0.0f;
volatile float gPitch = 0.0f;
volatile float gZoom = 1.0f;
volatile float gPanX = 0.0f;
volatile float gPanY = 0.0f;
volatile bool gSpinning = true;

const auto gStart = std::chrono::steady_clock::now();

void logError(const char* message) { __android_log_print(ANDROID_LOG_ERROR, kTag, "%s", message); }

float clampf(float v, float lo, float hi) { return std::max(lo, std::min(v, hi)); }

GLuint compileShader(GLenum type, const char* source) {
    const GLuint shader = glCreateShader(type);
    if (!shader) return 0;
    glShaderSource(shader, 1, &source, nullptr);
    glCompileShader(shader);
    GLint compiled = GL_FALSE;
    glGetShaderiv(shader, GL_COMPILE_STATUS, &compiled);
    if (compiled == GL_TRUE) return shader;
    GLint length = 0;
    glGetShaderiv(shader, GL_INFO_LOG_LENGTH, &length);
    std::string log(static_cast<size_t>(length > 1 ? length : 1), '\0');
    glGetShaderInfoLog(shader, length, nullptr, log.data());
    __android_log_print(ANDROID_LOG_ERROR, kTag, "Shader compile failed: %s", log.c_str());
    glDeleteShader(shader);
    return 0;
}

GLuint createProgram() {
    static constexpr char vertexSource[] = R"(#version 300 es
layout(location=0) in vec3 aPosition;
uniform float uAspect;
uniform float uSpin;
uniform float uYaw;
uniform float uPitch;
uniform float uZoom;
uniform vec2  uPan;
out float vLight;
void main() {
  float yaw = uSpin * 0.28 + uYaw;
  float c = cos(yaw), s = sin(yaw);
  vec3 p = vec3(c*aPosition.x + s*aPosition.z, aPosition.y, -s*aPosition.x + c*aPosition.z);
  float cp = cos(uPitch), sp = sin(uPitch);
  vec3 q = vec3(p.x, cp*p.y - sp*p.z, sp*p.y + cp*p.z);
  vec3 n = normalize(q);
  vLight = 0.28 + 0.72*max(dot(n, normalize(vec3(-0.45,0.70,0.85))), 0.0);
  float scale = 0.78 * max(uZoom, 0.05);
  vec2 screen = vec2(q.x * scale / max(uAspect,0.25), q.y * scale) + uPan;
  gl_Position = vec4(screen, q.z*0.25, 1.0);
}
)";
    static constexpr char fragmentSource[] = R"(#version 300 es
precision mediump float;
in float vLight;
out vec4 outColor;
void main(){ vec3 clay=vec3(0.30,0.57,0.76); outColor=vec4(clay*vLight,1.0); }
)";
    const GLuint vertex = compileShader(GL_VERTEX_SHADER, vertexSource);
    const GLuint fragment = compileShader(GL_FRAGMENT_SHADER, fragmentSource);
    if (!vertex || !fragment) { if (vertex) glDeleteShader(vertex); if (fragment) glDeleteShader(fragment); return 0; }
    const GLuint program = glCreateProgram();
    glAttachShader(program, vertex); glAttachShader(program, fragment); glLinkProgram(program);
    glDeleteShader(vertex); glDeleteShader(fragment);
    GLint linked = GL_FALSE; glGetProgramiv(program, GL_LINK_STATUS, &linked);
    if (linked == GL_TRUE) return program;
    GLint length = 0; glGetProgramiv(program, GL_INFO_LOG_LENGTH, &length);
    std::string log(static_cast<size_t>(length > 1 ? length : 1), '\0');
    glGetProgramInfoLog(program, length, nullptr, log.data());
    __android_log_print(ANDROID_LOG_ERROR, kTag, "Program link failed: %s", log.c_str());
    glDeleteProgram(program); return 0;
}

void releaseResources() {
    if (gEbo) glDeleteBuffers(1, &gEbo);
    if (gVbo) glDeleteBuffers(1, &gVbo);
    if (gVao) glDeleteVertexArrays(1, &gVao);
    if (gProgram) glDeleteProgram(gProgram);
    gEbo = gVbo = gVao = gProgram = 0;
    gIndexCount = 0;
    gAspectLocation = gSpinLocation = gYawLocation = gPitchLocation = gZoomLocation = gPanLocation = -1;
}

bool uploadRustSphere() {
    RustMesh* mesh = studio_mesh_new_sphere(48, 24);
    if (!mesh) { logError("Rust UV sphere creation failed"); return false; }
    const std::size_t vertices = studio_mesh_vertex_count(mesh);
    const std::size_t indices = studio_mesh_index_count(mesh);
    std::vector<float> positions(vertices * 3);
    std::vector<std::uint32_t> elements(indices);
    const bool copied = vertices > 0 && indices > 0 &&
        studio_mesh_copy_positions(mesh, positions.data(), positions.size()) == positions.size() &&
        studio_mesh_copy_indices(mesh, elements.data(), elements.size()) == elements.size();
    studio_mesh_destroy(mesh);
    if (!copied || indices > static_cast<std::size_t>(INT32_MAX)) { logError("Rust mesh buffer transfer failed"); return false; }

    glGenVertexArrays(1, &gVao); glBindVertexArray(gVao);
    glGenBuffers(1, &gVbo); glBindBuffer(GL_ARRAY_BUFFER, gVbo);
    glBufferData(GL_ARRAY_BUFFER, static_cast<GLsizeiptr>(positions.size()*sizeof(float)), positions.data(), GL_STATIC_DRAW);
    glEnableVertexAttribArray(0); glVertexAttribPointer(0,3,GL_FLOAT,GL_FALSE,3*static_cast<GLsizei>(sizeof(float)),nullptr);
    glGenBuffers(1, &gEbo); glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, gEbo);
    glBufferData(GL_ELEMENT_ARRAY_BUFFER, static_cast<GLsizeiptr>(elements.size()*sizeof(std::uint32_t)), elements.data(), GL_STATIC_DRAW);
    glBindVertexArray(0); glBindBuffer(GL_ARRAY_BUFFER,0);
    gIndexCount=static_cast<GLsizei>(indices);
    return glGetError()==GL_NO_ERROR;
}
}  // namespace

namespace studio {

void surfaceCreated() {
    releaseResources();
    glEnable(GL_DEPTH_TEST); glDepthFunc(GL_LEQUAL);
    glClearColor(0.035f,0.045f,0.065f,1.0f);
    // reset interactive camera on (re)create
    gYaw = 0.0f; gPitch = 0.0f; gZoom = 1.0f; gPanX = 0.0f; gPanY = 0.0f;
    gProgram=createProgram();
    if (!gProgram) { logError("Unable to initialize GLES3 shaders"); return; }
    gAspectLocation=glGetUniformLocation(gProgram,"uAspect");
    gSpinLocation=glGetUniformLocation(gProgram,"uSpin");
    gYawLocation=glGetUniformLocation(gProgram,"uYaw");
    gPitchLocation=glGetUniformLocation(gProgram,"uPitch");
    gZoomLocation=glGetUniformLocation(gProgram,"uZoom");
    gPanLocation=glGetUniformLocation(gProgram,"uPan");
    if (!uploadRustSphere()) { releaseResources(); return; }
}

void surfaceChanged(int width,int height) {
    gWidth=width>0?width:1; gHeight=height>0?height:1; glViewport(0,0,gWidth,gHeight);
}

void drawFrame() {
    glClear(GL_COLOR_BUFFER_BIT|GL_DEPTH_BUFFER_BIT);
    if (!gProgram||!gVao||gIndexCount<=0) return;
    const float elapsed=std::chrono::duration<float>(std::chrono::steady_clock::now()-gStart).count();
    const float spin = gSpinning ? elapsed : 0.0f;
    glUseProgram(gProgram);
    if(gAspectLocation>=0) glUniform1f(gAspectLocation, static_cast<float>(gWidth)/static_cast<float>(gHeight));
    if(gSpinLocation>=0)   glUniform1f(gSpinLocation, spin);
    if(gYawLocation>=0)    glUniform1f(gYawLocation, gYaw);
    if(gPitchLocation>=0)  glUniform1f(gPitchLocation, gPitch);
    if(gZoomLocation>=0)   glUniform1f(gZoomLocation, clampf(gZoom,0.05f,8.0f));
    if(gPanLocation>=0)    glUniform2f(gPanLocation, clampf(gPanX,-3.0f,3.0f), clampf(gPanY,-3.0f,3.0f));
    glBindVertexArray(gVao); glDrawElements(GL_TRIANGLES,gIndexCount,GL_UNSIGNED_INT,nullptr);
    glBindVertexArray(0); glUseProgram(0);
}

// --- input-driven camera (called from UI thread) ---
void orbit(float dx, float dy) {
    gYaw += dx;
    gPitch = clampf(gPitch + dy, -1.4f, 1.4f);
}
void zoom(float factor) {
    if (!(factor > 0.0f) || !std::isfinite(factor)) return;
    gZoom = clampf(gZoom * factor, 0.2f, 6.0f);
}
void pan(float dx, float dy) {
    gPanX = clampf(gPanX + dx, -3.0f, 3.0f);
    gPanY = clampf(gPanY - dy, -3.0f, 3.0f);
}
void resetCamera() { gYaw=0.0f; gPitch=0.0f; gZoom=1.0f; gPanX=0.0f; gPanY=0.0f; }
void setSpinning(bool on) { gSpinning = on; }

}  // namespace studio

extern "C" JNIEXPORT void JNICALL Java_com_mobile3dstudio_MainActivity_nativeSurfaceCreated(JNIEnv*,jclass){studio::surfaceCreated();}
extern "C" JNIEXPORT void JNICALL Java_com_mobile3dstudio_MainActivity_nativeSurfaceChanged(JNIEnv*,jclass,jint w,jint h){studio::surfaceChanged(w,h);}
extern "C" JNIEXPORT void JNICALL Java_com_mobile3dstudio_MainActivity_nativeDrawFrame(JNIEnv*,jclass){studio::drawFrame();}

extern "C" JNIEXPORT void JNICALL Java_com_mobile3dstudio_MainActivity_nativeOrbit(JNIEnv*,jclass,jfloat dx,jfloat dy){studio::orbit(dx,dy);}
extern "C" JNIEXPORT void JNICALL Java_com_mobile3dstudio_MainActivity_nativeZoom(JNIEnv*,jclass,jfloat factor){studio::zoom(factor);}
extern "C" JNIEXPORT void JNICALL Java_com_mobile3dstudio_MainActivity_nativePan(JNIEnv*,jclass,jfloat dx,jfloat dy){studio::pan(dx,dy);}
extern "C" JNIEXPORT void JNICALL Java_com_mobile3dstudio_MainActivity_nativeResetCamera(JNIEnv*,jclass){studio::resetCamera();}
extern "C" JNIEXPORT void JNICALL Java_com_mobile3dstudio_MainActivity_nativeSetSpinning(JNIEnv*,jclass,jboolean on){studio::setSpinning(on==JNI_TRUE);}
