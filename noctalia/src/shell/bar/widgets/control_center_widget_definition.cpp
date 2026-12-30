#include "shell/bar/widgets/control_center_widget_definition.h"

#include "shell/bar/glyph_button_definition.h"

const noctalia::bar::WidgetDefinition<ControlCenterWidget::Options>& controlCenterWidgetDefinition() {
  using Options = ControlCenterWidget::Options;

  static const noctalia::bar::WidgetDefinition<Options> definition{
      .type = "control-center",
      .fields = noctalia::bar::glyphButtonFields<Options>(
          noctalia::bar::field<&Options::customImageScale>({
              .key = "custom_image_scale",
              .minValue = 0.5,
              .maxValue = 3.0,
              .step = 0.05,
          })
      ),
      .glyph = [](const Options& options) { return options.glyph; },
  };
  return definition;
}
