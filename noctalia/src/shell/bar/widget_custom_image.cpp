#include "shell/bar/widget_custom_image.h"

#include "util/file_utils.h"

#include <cstdlib>
#include <fstream>
#include <regex>
#include <vector>

namespace widget_custom_image {

  WidgetCustomImage fromConfig(const std::string& path, bool colorize) {
    return {
        .path = FileUtils::expandUserPath(path).string(),
        .colorize = colorize,
    };
  }

  float intrinsicAspect(const std::string& path) {
    std::ifstream file(path, std::ios::binary);
    if (!file.is_open()) {
      return 1.0F;
    }
    std::string head(4096, '\0');
    file.read(head.data(), static_cast<std::streamsize>(head.size()));
    head.resize(static_cast<std::size_t>(file.gcount()));

    if (head.size() >= 24 && head.compare(1, 3, "PNG") == 0) {
      const auto be32 = [&](std::size_t o) {
        return (static_cast<std::uint32_t>(static_cast<unsigned char>(head[o])) << 24)
            | (static_cast<std::uint32_t>(static_cast<unsigned char>(head[o + 1])) << 16)
            | (static_cast<std::uint32_t>(static_cast<unsigned char>(head[o + 2])) << 8)
            | static_cast<std::uint32_t>(static_cast<unsigned char>(head[o + 3]));
      };
      const float w = static_cast<float>(be32(16));
      const float h = static_cast<float>(be32(20));
      return (w > 0.0F && h > 0.0F) ? w / h : 1.0F;
    }

    // First <svg ...> tag: prefer viewBox, fall back to width/height attributes.
    const auto svgPos = head.find("<svg");
    if (svgPos == std::string::npos) {
      return 1.0F;
    }
    const auto tagEnd = head.find('>', svgPos);
    const std::string tag = head.substr(svgPos, tagEnd == std::string::npos ? std::string::npos : tagEnd - svgPos);
    static const std::regex kViewBox(R"(viewBox\s*=\s*"\s*[-+0-9.eE]+[\s,]+[-+0-9.eE]+[\s,]+([-+0-9.eE]+)[\s,]+([-+0-9.eE]+))");
    static const std::regex kWidth(R"re(\swidth\s*=\s*"([0-9.]+))re");
    static const std::regex kHeight(R"re(\sheight\s*=\s*"([0-9.]+))re");
    std::smatch m;
    float w = 0.0F;
    float h = 0.0F;
    if (std::regex_search(tag, m, kViewBox)) {
      w = std::strtof(m[1].str().c_str(), nullptr);
      h = std::strtof(m[2].str().c_str(), nullptr);
    } else {
      std::smatch mw;
      std::smatch mh;
      if (std::regex_search(tag, mw, kWidth) && std::regex_search(tag, mh, kHeight)) {
        w = std::strtof(mw[1].str().c_str(), nullptr);
        h = std::strtof(mh[1].str().c_str(), nullptr);
      }
    }
    return (w > 0.0F && h > 0.0F) ? w / h : 1.0F;
  }

} // namespace widget_custom_image
