#pragma once

#include "shell/bar/widget.h"
#include "ui/palette.h"

class Box;

// A thin line between widgets: a vertical rule on a horizontal bar, a horizontal one on a vertical bar.
class DividerWidget : public Widget {
public:
  struct Options {
    float thickness = 1.0F; // line width in logical pixels before content-scale
    float length = 0.5F;    // fraction of the bar thickness the line spans (0.1 to 1.0)
    ColorSpec lineColor = colorSpecFromRole(ColorRole::OutlineVariant);
    float opacity = 1.0F;
  };

  DividerWidget(bool verticalBar, Options options);

  void create() override;

  bool isBarClickThrough() const noexcept override { return true; }

private:
  void doLayout(Renderer& renderer, float containerWidth, float containerHeight) override;

  bool m_verticalBar = false;
  Options m_options;
  Box* m_line = nullptr;
};
