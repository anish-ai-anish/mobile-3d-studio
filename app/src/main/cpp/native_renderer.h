#pragma once

namespace studio {

void surfaceCreated();
void surfaceChanged(int width, int height);
void drawFrame();

// input-driven camera
void orbit(float dx, float dy);
void zoom(float factor);
void pan(float dx, float dy);
void resetCamera();
void setSpinning(bool on);

}  // namespace studio
