#pragma once

#include "Platform/RobloxPlatform.hpp"

#include <unordered_map>

/// The file in a workspace root that switches the language server to the custom platform
const std::string kFillsFileName = "fills.lsp";

/// A platform for engines that are not Roblox but share its instance-tree model.
/// Everything Roblox hardcodes (the `game` global, `GetService`, the base instance class, script classes, ...)
/// is read from `fills.lsp`, and the instance tree is read from a sourcemap-format "tree" file whose nodes may
/// carry a `type` field pointing at any type from the definitions files.
class CustomPlatform : public RobloxPlatform
{
private:
    std::vector<std::string> services{};
    bool servicesFromFills = false;
    std::vector<std::string> commonServices{};
    std::optional<std::string> treeFile = std::nullopt;
    std::vector<std::pair<std::string, std::string>> pathTypes{};
    std::string fillsError{};

public:
    enum class ColorFormat
    {
        Rgb,
        Unit,
        Hsv,
        Hex,
    };

    struct ColorCall
    {
        lsp::Range range;
        ColorFormat format;
        std::string callee;
        std::string rest;
    };

private:
    std::unordered_map<std::string, std::vector<ColorCall>> colorCalls{};

public:
    CustomPlatform(WorkspaceFileResolver* fileResolver = nullptr, WorkspaceFolder* workspaceFolder = nullptr);

    static bool hasFillsFile(const Uri& root);

    /// Parses `fills.lsp` contents, replacing the current configuration. Returns an error message on failure.
    std::optional<std::string> applyFills(const std::string& contents);
    bool loadFills();

    bool usesRobloxDataModel() const override
    {
        return false;
    }

    std::vector<std::string> getServiceNames() const override;
    std::vector<std::string> getCommonServiceNames() const override;
    std::string getSourcemapFileName(const ClientConfiguration& config) const override;
    void decorateSourceNodes() override;

    void onDidChangeWatchedFiles(const lsp::FileEvent& change) override;
    void setupWithConfiguration(const ClientConfiguration& config) override;

    lsp::DocumentColorResult documentColor(const TextDocument& textDocument, const Luau::SourceModule& module) override;
    lsp::ColorPresentationResult colorPresentation(const lsp::ColorPresentationParams& params) override;

    bool handleNotification(const std::string& method, std::optional<json> params) override
    {
        return false;
    }
};
