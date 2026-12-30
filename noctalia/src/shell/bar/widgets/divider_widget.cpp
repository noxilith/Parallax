#include "shell/bar/widgets/divider_widget.h"

#include "render/scene/node.h"
#include "ui/builders.h"
#include "ui/controls/box.h"

#include <algorithm>
#include <cmath>

DividerWidget::DividerWidget(bool verticalBar, Options options) : m_verticalBar(verticalBar), m_options(options) {}

void DividerWidget::create() {
  auto line = ui::box({
      .out = &m_line,
      .fill = m_options.lineColor,
      .radius = 0.0F,
  });
  line->setHitTestVisible(false);
  setRoot(std::move(line));
}

void DividerWidget::doLayout(Renderer& /*renderer*/, float containerWidth, float containerHeight) {
  if (m_line == nullptr) {
    return;
  }
  // The bar's thickness is its smaller dimension.
  const float barThickness = std::max(1.0F, std::min(containerWidth, containerHeight));
  const float span = std::max(1.0F, std::round(barThickness * std::clamp(m_options.length, 0.1F, 1.0F)));
  const float width = std::max(1.0F, std::round(m_options.thickness * m_contentScale));

  ColorSpec color = m_options.lineColor;
  color.alpha *= std::clamp(m_options.opacity, 0.0F, 1.0F);
  m_line->setFill(color);
  m_line->setRadius(width * 0.5F);
  const float w = m_verticalBar ? span : width;
  const float h = m_verticalBar ? width : span;
  m_line->setFrameSize(w, h);
  root()->setSize(w, h);
}
