#pragma once

#include "shell/bar/widget.h"
#include "shell/bar/widget_custom_image.h"

#include <cstdint>
#include <string>

class Glyph;
class Image;
struct wl_output;

class ControlCenterWidget : public Widget {
public:
  struct Options {
    std::string glyph = "noctalia";
    // Bare asset name resolved inside the installed assets directory (Singularity logo).
    // Empty shows the glyph instead; a non-default `glyph` also keeps the glyph unless an image is set.
    std::string customImage = "singularity.svg";
    bool customImageColorize = true;
    // Multiplier on the default logo size (0.85 of the bar thickness tall, width following the image aspect).
    float customImageScale = 1.0F;
  };

  ControlCenterWidget(wl_output* output, Options options);

  void create() override;

private:
  void doLayout(Renderer& renderer, float containerWidth, float containerHeight) override;
  std::string m_barGlyphId;
  WidgetCustomImage m_customImage;
  float m_imageScale = 1.0F;
  float m_imageAspect = 1.0F;
  Glyph* m_glyph = nullptr;
  Image* m_image = nullptr;
};
