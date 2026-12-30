#include "shell/bar/widgets/control_center_widget.h"

#include "core/files/resource_paths.h"
#include "render/scene/input_area.h"
#include "render/scene/node.h"
#include "ui/builders.h"
#include "ui/controls/image.h"
#include "ui/palette.h"
#include "ui/style.h"

#include <algorithm>
#include <cmath>
#include <memory>
#include <string_view>

namespace {

  constexpr std::string_view kDefaultImage = "singularity.svg";
  constexpr std::string_view kDefaultGlyph = "noctalia";

  std::string resolveImagePath(const ControlCenterWidget::Options& options) {
    if (options.customImage != kDefaultImage) {
      return options.customImage;
    }
    // Default image: a config that picked its own glyph keeps showing that glyph.
    if (options.glyph != kDefaultGlyph) {
      return {};
    }
    return paths::assetPath(kDefaultImage).string();
  }

} // namespace

ControlCenterWidget::ControlCenterWidget(wl_output* /*output*/, Options options)
    : m_barGlyphId(options.glyph),
      m_customImage(widget_custom_image::fromConfig(resolveImagePath(options), options.customImageColorize)),
      m_imageScale(std::clamp(options.customImageScale, 0.5F, 3.0F)) {
  if (m_customImage.enabled()) {
    m_imageAspect = std::clamp(widget_custom_image::intrinsicAspect(m_customImage.path), 0.2F, 5.0F);
  }
}

void ControlCenterWidget::create() {
  auto area = ui::inputArea({});

  if (m_customImage.enabled()) {
    area->addChild(ui::image({.out = &m_image, .fit = ImageFit::Contain}));
  } else {
    area->addChild(
        ui::glyph({
            .out = &m_glyph,
            .glyph = m_barGlyphId,
            .glyphSize = Style::baseGlyphSize * m_contentScale * kBarIconScale,
            .color = widgetIconColorOr(colorSpecFromRole(ColorRole::OnSurface)),
        })
    );
  }

  setRoot(std::move(area));
}

void ControlCenterWidget::doLayout(Renderer& renderer, float containerWidth, float containerHeight) {
  auto* node = root();
  if (node == nullptr) {
    return;
  }

  if (m_image != nullptr) {
    // Fit area: ~0.61 of the bar thickness tall (the bar's thickness is its smaller dimension), as wide as the
    // image aspect asks for, so a wide logo is not shrunk into a square.
    const float thickness = std::max(1.0F, std::min(containerWidth, containerHeight));
    const float height = std::max(1.0F, std::round(thickness * 0.612F * m_imageScale));
    const float width = std::max(1.0F, std::round(height * m_imageAspect));
    widget_custom_image::syncFrame(
        *m_image, renderer, m_customImage, width, height, widgetIconColorOr(colorSpecFromRole(ColorRole::Primary))
    );
    node->setSize(m_image->width(), m_image->height());
  } else if (m_glyph != nullptr) {
    m_glyph->setGlyphSize(Style::baseGlyphSize * m_contentScale * kBarIconScale);
    m_glyph->setColor(widgetIconColorOr(colorSpecFromRole(ColorRole::OnSurface)));
    m_glyph->measure(renderer);
    node->setSize(m_glyph->width(), m_glyph->height());
  }
}
