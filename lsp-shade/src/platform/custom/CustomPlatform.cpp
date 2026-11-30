#include "Platform/CustomPlatform.hpp"

#include "LSP/Workspace.hpp"
#include "LuauFileUtils.hpp"
#include "Luau/StringUtils.h"
#include "Luau/TimeTrace.h"

static const char* kFillsWatchingRegistrationId = "fillsWatching";

CustomPlatform::CustomPlatform(WorkspaceFileResolver* fileResolver, WorkspaceFolder* workspaceFolder)
    : RobloxPlatform(fileResolver, workspaceFolder)
{
    loadFills();
}

bool CustomPlatform::hasFillsFile(const Uri& root)
{
    return Luau::FileUtils::exists(root.resolvePath(kFillsFileName).fsPath());
}

static void readString(const json& j, const char* key, std::string& target)
{
    if (auto it = j.find(key); it != j.end() && it->is_string())
        target = it->get<std::string>();
}

static void readList(const json& j, const char* key, std::vector<std::string>& target)
{
    auto it = j.find(key);
    if (it == j.end())
        return;
    if (it->is_string())
    {
        target = {it->get<std::string>()};
        return;
    }
    if (!it->is_array())
        throw std::runtime_error(std::string("\"") + key + "\" must be a string or a list of strings");
    target.clear();
    for (const auto& item : *it)
    {
        if (!item.is_string())
            throw std::runtime_error(std::string("\"") + key + "\" must only contain strings");
        target.push_back(item.get<std::string>());
    }
}

std::optional<std::string> CustomPlatform::applyFills(const std::string& contents)
{
    InstanceTreeNames parsedNames{};
    std::vector<std::string> parsedServices{};
    bool parsedServicesFromFills = false;
    std::vector<std::string> parsedCommonServices{};
    std::optional<std::string> parsedTreeFile = std::nullopt;
    std::vector<std::pair<std::string, std::string>> parsedPathTypes{};

    try
    {
        auto j = json::parse(contents, nullptr, true, true);
        if (!j.is_object())
            return "fills.lsp must contain a JSON object";

        if (auto root = j.find("root"); root != j.end())
        {
            if (root->is_string())
                parsedNames.rootGlobal = root->get<std::string>();
            else if (root->is_object())
            {
                readString(*root, "global", parsedNames.rootGlobal);
                readString(*root, "className", parsedNames.rootClass);
            }
        }

        readString(j, "instanceClass", parsedNames.instanceClass);
        readString(j, "serviceProvider", parsedNames.serviceProviderClass);
        readString(j, "serviceGetter", parsedNames.serviceGetter);
        readString(j, "scriptGlobal", parsedNames.scriptGlobal);
        readList(j, "globals", parsedNames.looseGlobals);
        readString(j, "parentProperty", parsedNames.parentProperty);
        readString(j, "findChild", parsedNames.findChild);
        readString(j, "waitForChild", parsedNames.waitForChild);
        readString(j, "findAncestor", parsedNames.findAncestor);
        readList(j, "moduleClasses", parsedNames.moduleClasses);
        readList(j, "serverScriptClasses", parsedNames.serverScriptClasses);
        readList(j, "clientScriptClasses", parsedNames.clientScriptClasses);
        readList(j, "runnableScriptClasses", parsedNames.runnableScriptClasses);
        readList(j, "serverContainers", parsedNames.serverContainers);
        readList(j, "clientContainers", parsedNames.clientContainers);

        if (j.contains("services"))
        {
            readList(j, "services", parsedServices);
            parsedServicesFromFills = true;
        }
        readList(j, "commonServices", parsedCommonServices);

        if (auto tree = j.find("tree"); tree != j.end() && tree->is_string())
            parsedTreeFile = tree->get<std::string>();

        if (auto types = j.find("types"); types != j.end())
        {
            if (!types->is_object())
                return "\"types\" must map instance paths to type names";
            for (const auto& [path, type] : types->items())
            {
                if (!type.is_string())
                    return "\"types\" entry \"" + path + "\" must be a type name";
                parsedPathTypes.emplace_back(path, type.get<std::string>());
            }
        }
    }
    catch (const std::exception& e)
    {
        return std::string("fills.lsp is invalid: ") + e.what();
    }

    names = std::move(parsedNames);
    services = std::move(parsedServices);
    servicesFromFills = parsedServicesFromFills;
    commonServices = std::move(parsedCommonServices);
    treeFile = std::move(parsedTreeFile);
    pathTypes = std::move(parsedPathTypes);
    return std::nullopt;
}

bool CustomPlatform::loadFills()
{
    LUAU_TIMETRACE_SCOPE("CustomPlatform::loadFills", "LSP");
    if (!workspaceFolder || workspaceFolder->isNullWorkspace())
        return false;

    auto path = workspaceFolder->rootUri.resolvePath(kFillsFileName);
    auto contents = Luau::FileUtils::readFile(path.fsPath());
    if (!contents)
    {
        fillsError = "Could not read " + path.toString();
        return false;
    }

    if (auto error = applyFills(*contents))
    {
        fillsError = *error;
        if (workspaceFolder->client)
            workspaceFolder->client->sendWindowMessage(lsp::MessageType::Error, fillsError);
        return false;
    }

    fillsError.clear();
    return true;
}

std::vector<std::string> CustomPlatform::getServiceNames() const
{
    if (servicesFromFills)
        return services;

    std::vector<std::string> fromTree;
    if (rootSourceNode)
        for (const auto* child : rootSourceNode->children)
            fromTree.push_back(child->name);
    return fromTree;
}

std::vector<std::string> CustomPlatform::getCommonServiceNames() const
{
    return commonServices;
}

std::string CustomPlatform::getSourcemapFileName(const ClientConfiguration& config) const
{
    return treeFile.value_or(config.sourcemap.sourcemapFile);
}

void CustomPlatform::decorateSourceNodes()
{
    if (!rootSourceNode)
        return;

    for (const auto& [path, type] : pathTypes)
    {
        SourceNode* node = rootSourceNode;
        auto segments = Luau::split(path, '.');
        size_t start = 0;
        if (!segments.empty() && (segments[0] == names.rootGlobal || segments[0] == rootSourceNode->name))
            start = 1;

        for (size_t index = start; index < segments.size() && node; ++index)
        {
            auto child = node->findChild(std::string(segments[index]));
            node = child ? *child : nullptr;
        }

        if (node)
            node->typeName = type;
        else if (workspaceFolder && workspaceFolder->client)
            workspaceFolder->client->sendLogMessage(lsp::MessageType::Warning, "fills.lsp: no tree node at \"" + path + "\" for type " + type);
    }
}

void CustomPlatform::onDidChangeWatchedFiles(const lsp::FileEvent& change)
{
    if (change.uri == workspaceFolder->rootUri.resolvePath(kFillsFileName))
    {
        workspaceFolder->client->sendLogMessage(lsp::MessageType::Info, "fills.lsp changed for workspace " + workspaceFolder->name);
        if (loadFills())
        {
            updateSourceMap();
            workspaceFolder->client->sendWindowMessage(lsp::MessageType::Info,
                "fills.lsp reloaded. Changes to services or global names apply fully after restarting the language server");
        }
        return;
    }

    RobloxPlatform::onDidChangeWatchedFiles(change);
}

void CustomPlatform::setupWithConfiguration(const ClientConfiguration& config)
{
    LUAU_TIMETRACE_SCOPE("CustomPlatform::setupWithConfiguration", "LSP");
    auto client = workspaceFolder->client;
    auto treeFileName = getSourcemapFileName(config);

    client->sendTrace("workspace: custom platform enabled through " + kFillsFileName);
    if (!fillsError.empty())
        client->sendWindowMessage(lsp::MessageType::Error, fillsError);

    if (!workspaceFolder->isNullWorkspace() && !updateSourceMap())
        client->sendWindowMessage(lsp::MessageType::Warning,
            "Could not load the tree file " + treeFileName + " for workspace '" + workspaceFolder->name + "'. Instance types are unavailable");

    if (client->capabilities.workspace && client->capabilities.workspace->didChangeWatchedFiles &&
        client->capabilities.workspace->didChangeWatchedFiles->dynamicRegistration)
    {
        client->unregisterCapability(kFillsWatchingRegistrationId, "workspace/didChangeWatchedFiles");
        std::vector<lsp::FileSystemWatcher> watchers{};
        watchers.push_back(lsp::FileSystemWatcher{"**/" + kFillsFileName});
        watchers.push_back(lsp::FileSystemWatcher{"**/" + treeFileName});
        client->registerCapability(
            kFillsWatchingRegistrationId, "workspace/didChangeWatchedFiles", lsp::DidChangeWatchedFilesRegistrationOptions{watchers});
    }
}
