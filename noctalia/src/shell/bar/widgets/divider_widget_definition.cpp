#include "shell/bar/widgets/divider_widget_definition.h"

const noctalia::bar::WidgetDefinition<DividerWidget::Options>& dividerWidgetDefinition() {
  using noctalia::bar::field;
  using Options = DividerWidget::Options;

  static const noctalia::bar::WidgetDefinition<Options> definition{
      .type = "divider",
      .fields =
          {
              field<&Options::thickness>({
                  .key = "thickness",
                  .minValue = 1.0,
                  .maxValue = 8.0,
                  .step = 1.0,
              }),
              field<&Options::length>({
                  .key = "length",
                  .minValue = 0.1,
                  .maxValue = 1.0,
                  .step = 0.05,
              }),
              field<&Options::lineColor>({
                  .key = "line_color",
              }),
              field<&Options::opacity>({
                  .key = "opacity",
                  .minValue = 0.0,
                  .maxValue = 1.0,
                  .step = 0.05,
              }),
          },
      // Dividers are click-through, like spacers.
      .commonOverrides = {
          {
              .key = "interactive",
              .defaultValue = false,
          },
      },
  };
  return definition;
}
