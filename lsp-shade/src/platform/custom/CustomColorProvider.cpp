#include "Platform/CustomPlatform.hpp"

#include "LSP/ColorProvider.hpp"
#include "LSP/Workspace.hpp"

#include <algorithm>
#include <array>
#include <cctype>
#include <cmath>
#include <optional>
#include <string>
#include <string_view>
#include <unordered_map>

namespace
{
using ColorFormat = CustomPlatform::ColorFormat;
using ColorTargets = std::unordered_map<std::string, ColorFormat>;

std::string_view trim(std::string_view text)
{
    while (!text.empty() && std::isspace(static_cast<unsigned char>(text.front())))
        text.remove_prefix(1);
    while (!text.empty() && std::isspace(static_cast<unsigned char>(text.back())))
        text.remove_suffix(1);
    return text;
}

bool startsWith(std::string_view text, std::string_view prefix)
{
    return text.substr(0, prefix.size()) == prefix;
}

bool consume(std::string_view& text, std::string_view prefix)
{
    if (!startsWith(text, prefix))
        return false;
    text.remove_prefix(prefix.size());
    text = trim(text);
    return true;
}

std::string identifier(std::string_view& text)
{
    size_t length = 0;
    while (length < text.size() && (std::isalnum(static_cast<unsigned char>(text[length])) || text[length] == '_'))
        length++;
    if (length == 0 || std::isdigit(static_cast<unsigned char>(text[0])))
        return {};
    std::string name(text.substr(0, length));
    text.remove_prefix(length);
    return name;
}

std::optional<ColorFormat> parseAttribute(std::string_view line)
{
    std::string_view rest = line;
    if (!consume(rest, "--![TakeColor"))
        return std::nullopt;
    if (startsWith(rest, "]"))
        return ColorFormat::Rgb;
    if (!startsWith(rest, "("))
        return std::nullopt;
    size_t close = rest.find(")]");
    if (close == std::string_view::npos)
        return std::nullopt;
    std::string name(trim(rest.substr(1, close - 1)));
    std::transform(name.begin(), name.end(), name.begin(), [](unsigned char character) { return static_cast<char>(std::tolower(character)); });
    if (name.empty() || name == "rgb")
        return ColorFormat::Rgb;
    if (name == "unit" || name == "scale")
        return ColorFormat::Unit;
    if (name == "hsv")
        return ColorFormat::Hsv;
    if (name == "hex")
        return ColorFormat::Hex;
    return std::nullopt;
}

void addTarget(std::string_view line, ColorFormat format, const std::string& table, bool inClass, ColorTargets& targets)
{
    std::string_view view = line;
    if (consume(view, "declare function "))
    {
        if (auto name = identifier(view); !name.empty())
            targets[name] = format;
        return;
    }
    if (inClass && consume(view, "function "))
    {
        if (auto name = identifier(view); !name.empty())
            targets["*" + name] = format;
        return;
    }
    if (!table.empty())
    {
        if (auto name = identifier(view); !name.empty())
            targets[table + "." + name] = format;
        return;
    }
    if (consume(view, "local function "))
    {
        if (auto name = identifier(view); !name.empty())
            targets[name] = format;
        return;
    }
    consume(view, "local ");
    bool function = consume(view, "function ");
    std::string path = identifier(view);
    if (path.empty())
        return;
    while (view.size() > 1 && (view.front() == '.' || view.front() == ':') && (std::isalpha(static_cast<unsigned char>(view[1])) || view[1] == '_'))
    {
        bool method = view.front() == ':';
        view.remove_prefix(1);
        std::string member = identifier(view);
        if (member.empty())
            return;
        if (method)
        {
            targets["*" + member] = format;
            return;
        }
        path += "." + member;
    }
    view = trim(view);
    if (function || startsWith(view, "="))
    {
        targets[path] = format;
        return;
    }
    if (startsWith(view, ":") && !startsWith(view, "::"))
        targets["*" + path] = format;
}

void scanAnnotations(const std::string& source, ColorTargets& targets)
{
    std::optional<ColorFormat> pending;
    std::string table;
    bool inClass = false;
    size_t start = 0;
    while (start <= source.size())
    {
        size_t end = source.find('\n', start);
        if (end == std::string::npos)
            end = source.size();
        std::string_view line = trim(std::string_view(source).substr(start, end - start));
        start = end + 1;
        if (line.empty())
            continue;
        if (auto format = parseAttribute(line))
        {
            pending = format;
            continue;
        }
        if (startsWith(line, "--"))
            continue;

        if (startsWith(line, "declare class ") || (startsWith(line, "declare extern type ") && line.size() >= 5 && line.substr(line.size() - 5) == " with"))
        {
            inClass = true;
            table.clear();
        }
        else if (inClass && line == "end")
        {
            inClass = false;
        }
        else if (startsWith(line, "declare ") && !startsWith(line, "declare function ") && line.back() == '{')
        {
            std::string_view view = line;
            consume(view, "declare ");
            table = identifier(view);
            pending.reset();
            continue;
        }
        else if (!table.empty() && startsWith(line, "}"))
        {
            table.clear();
        }

        if (!pending)
            continue;
        ColorFormat format = *pending;
        pending.reset();
        addTarget(line, format, table, inClass, targets);
    }
}

std::string formatDouble(double value)
{
    std::string text = std::to_string(value);
    size_t decimal = text.find('.');
    if (decimal != std::string::npos)
    {
        size_t last = std::max(text.find_last_not_of('0'), decimal);
        text.erase(last + 1);
        if (text.back() == '.')
            text.pop_back();
    }
    return text;
}

std::string expressionName(Luau::AstExpr* expression)
{
    if (auto global = expression->as<Luau::AstExprGlobal>())
        return global->name.value;
    if (auto local = expression->as<Luau::AstExprLocal>())
        return local->local->name.value;
    if (auto index = expression->as<Luau::AstExprIndexName>())
    {
        std::string base = expressionName(index->expr);
        if (!base.empty())
            return base + "." + index->index.value;
    }
    return {};
}

struct ColorCallVisitor : public Luau::AstVisitor
{
    const TextDocument* textDocument;
    const ColorTargets* targets;
    std::vector<lsp::ColorInformation> colors{};
    std::vector<CustomPlatform::ColorCall> calls{};

    ColorCallVisitor(const TextDocument* textDocument, const ColorTargets* targets)
        : textDocument(textDocument)
        , targets(targets)
    {
    }

    std::optional<ColorFormat> lookup(const std::string& key) const
    {
        if (auto it = targets->find(key); it != targets->end())
            return it->second;
        return std::nullopt;
    }

    std::optional<ColorFormat> formatOf(Luau::AstExprCall* call) const
    {
        if (auto index = call->func->as<Luau::AstExprIndexName>())
        {
            if (!call->self)
            {
                std::string base = expressionName(index->expr);
                if (!base.empty())
                    if (auto format = lookup(base + "." + index->index.value))
                        return format;
            }
            return lookup(std::string("*") + index->index.value);
        }
        std::string name = expressionName(call->func);
        if (name.empty())
            return std::nullopt;
        return lookup(name);
    }

    std::string text(const Luau::Location& from, const Luau::Location& to) const
    {
        return textDocument->getText(lsp::Range{textDocument->convertPosition(from.begin), textDocument->convertPosition(to.end)});
    }

    bool visit(Luau::AstExprCall* call) override
    {
        auto format = formatOf(call);
        if (!format)
            return true;

        std::array<double, 3> color = {0.0, 0.0, 0.0};
        size_t used = 0;
        if (*format == ColorFormat::Hex)
        {
            if (call->args.size < 1)
                return true;
            auto string = call->args.data[0]->as<Luau::AstExprConstantString>();
            if (!string)
                return true;
            try
            {
                RGB rgb = hexToRgb(std::string(string->value.data, string->value.size));
                color = {rgb.r / 255.0, rgb.g / 255.0, rgb.b / 255.0};
            }
            catch (const std::exception&)
            {
                return true;
            }
            used = 1;
        }
        else
        {
            used = std::min<size_t>(call->args.size, 3);
            for (size_t index = 0; index < used; index++)
            {
                auto number = call->args.data[index]->as<Luau::AstExprConstantNumber>();
                if (!number)
                    return true;
                color[index] = number->value;
            }
            if (*format == ColorFormat::Rgb)
            {
                for (auto& channel : color)
                    channel /= 255.0;
            }
            else if (*format == ColorFormat::Hsv)
            {
                RGB rgb = hsvToRgb({color[0], color[1], color[2]});
                color = {rgb.r / 255.0, rgb.g / 255.0, rgb.b / 255.0};
            }
        }

        lsp::Range range{textDocument->convertPosition(call->location.begin), textDocument->convertPosition(call->location.end)};
        std::string rest;
        if (call->args.size > used)
            rest = text(call->args.data[used]->location, call->args.data[call->args.size - 1]->location);

        colors.emplace_back(lsp::ColorInformation{
            range, {std::clamp(color[0], 0.0, 1.0), std::clamp(color[1], 0.0, 1.0), std::clamp(color[2], 0.0, 1.0), 1.0}});
        calls.emplace_back(CustomPlatform::ColorCall{range, *format, text(call->func->location, call->func->location), rest});
        return true;
    }
};
}

lsp::DocumentColorResult CustomPlatform::documentColor(const TextDocument& textDocument, const Luau::SourceModule& module)
{
    ColorTargets targets;
    if (workspaceFolder)
        for (const auto& source : workspaceFolder->definitionsSources())
            scanAnnotations(source, targets);
    scanAnnotations(textDocument.getText(), targets);

    std::string key = textDocument.uri().toString();
    if (targets.empty() || !module.root)
    {
        colorCalls.erase(key);
        return {};
    }

    ColorCallVisitor visitor{&textDocument, &targets};
    module.root->visit(&visitor);
    colorCalls[key] = std::move(visitor.calls);
    return visitor.colors;
}

lsp::ColorPresentationResult CustomPlatform::colorPresentation(const lsp::ColorPresentationParams& params)
{
    auto it = colorCalls.find(params.textDocument.uri.toString());
    if (it == colorCalls.end())
        return {};
    auto call = std::find_if(it->second.begin(), it->second.end(), [&](const ColorCall& entry) { return entry.range == params.range; });
    if (call == it->second.end())
        return {};

    RGB rgb{
        static_cast<int>(std::round(std::clamp(params.color.red, 0.0, 1.0) * 255.0)),
        static_cast<int>(std::round(std::clamp(params.color.green, 0.0, 1.0) * 255.0)),
        static_cast<int>(std::round(std::clamp(params.color.blue, 0.0, 1.0) * 255.0)),
    };

    std::string arguments;
    switch (call->format)
    {
    case ColorFormat::Rgb:
        arguments = std::to_string(rgb.r) + ", " + std::to_string(rgb.g) + ", " + std::to_string(rgb.b);
        break;
    case ColorFormat::Unit:
        arguments = formatDouble(params.color.red) + ", " + formatDouble(params.color.green) + ", " + formatDouble(params.color.blue);
        break;
    case ColorFormat::Hsv:
    {
        HSV hsv = rgbToHsv(rgb);
        arguments = formatDouble(hsv.h) + ", " + formatDouble(hsv.s) + ", " + formatDouble(hsv.v);
        break;
    }
    case ColorFormat::Hex:
        arguments = "\"" + rgbToHex(rgb) + "\"";
        break;
    }
    if (!call->rest.empty())
        arguments += ", " + call->rest;

    return {lsp::ColorPresentation{call->callee + "(" + arguments + ")"}};
}
