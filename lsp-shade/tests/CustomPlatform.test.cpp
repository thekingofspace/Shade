#include "doctest.h"
#include "Fixture.h"
#include "Platform/CustomPlatform.hpp"
#include "LSP/IostreamHelpers.hpp"

static const char* kEngineDefinitions = R"(
declare extern type EngineInstance with
    Name: string
    Parent: EngineInstance?
    function Locate(self, name: string): EngineInstance?
    function Await(self, name: string): EngineInstance
end

declare extern type Engine extends EngineInstance with
    function Service(self, name: string): EngineInstance
end

declare extern type Storage extends EngineInstance with
end

declare extern type Lighting extends EngineInstance with
end

declare extern type Box extends EngineInstance with
end

declare extern type Code extends EngineInstance with
end

declare extern type Character extends EngineInstance with
    Health: number
end

export type Settings = { volume: number }

declare engine: Engine
declare source: EngineInstance
)";

static const char* kEngineFills = R"({
    "root": { "global": "engine", "className": "Engine" },
    "instanceClass": "EngineInstance",
    "serviceProvider": "Engine",
    "serviceGetter": "Service",
    "scriptGlobal": "source",
    "globals": [],
    "findChild": "Locate",
    "waitForChild": "Await",
    "findAncestor": "LocateAncestor",
    "moduleClasses": ["Code"],
    "serverScriptClasses": [],
    "clientScriptClasses": [],
    "runnableScriptClasses": [],
    "services": ["Storage", "Lighting"],
    "commonServices": ["Storage"],
    "types": { "Storage.Config": "Settings" }
})";

static const char* kEngineTree = R"({
    "name": "Game",
    "className": "Engine",
    "children": [
        {
            "name": "Storage",
            "className": "Storage",
            "children": [
                { "name": "Util", "className": "Code", "filePaths": ["Util.luau"] },
                { "name": "Hero", "className": "Box", "type": "Character" },
                { "name": "Config", "className": "Box" }
            ]
        },
        { "name": "Lighting", "className": "Lighting" }
    ]
})";

static CustomPlatform* useCustomPlatform(Fixture& fixture)
{
    fixture.tempDir.write_child(kFillsFileName, kEngineFills);
    fixture.client->globalConfig.platform.type = LSPPlatformConfig::Standard;
    fixture.workspace.platform = LSPPlatform::getPlatform(fixture.client->globalConfig, &fixture.workspace.fileResolver, &fixture.workspace);
    fixture.workspace.fileResolver.platform = fixture.workspace.platform.get();
    fixture.workspace.fileResolver.requireSuggester = fixture.workspace.fileResolver.platform->getRequireSuggester();
    auto* platform = dynamic_cast<CustomPlatform*>(fixture.workspace.platform.get());
    REQUIRE_MESSAGE(platform, "a fills.lsp file should select the custom platform");
    fixture.loadDefinition("@engine", kEngineDefinitions);
    fixture.loadSourcemap(kEngineTree);
    return platform;
}

static std::optional<lsp::CompletionItem> findItem(const std::vector<lsp::CompletionItem>& items, const std::string& label)
{
    for (const auto& item : items)
        if (item.label == label)
            return item;
    return std::nullopt;
}

TEST_SUITE_BEGIN("CustomPlatform");

TEST_CASE_FIXTURE(Fixture, "fills_file_selects_the_custom_platform_and_names")
{
    auto* platform = useCustomPlatform(*this);
    CHECK_EQ(platform->names.rootGlobal, "engine");
    CHECK_EQ(platform->names.serviceGetter, "Service");
    CHECK_EQ(platform->names.instanceClass, "EngineInstance");
    CHECK(platform->names.isModuleClass("Code"));
    CHECK_FALSE(platform->names.isModuleClass("ModuleScript"));
    CHECK_EQ(platform->getServiceNames(), std::vector<std::string>{"Storage", "Lighting"});
}

TEST_CASE_FIXTURE(Fixture, "tree_types_resolve_through_the_custom_service_getter")
{
    useCustomPlatform(*this);
    newDocument("Util.luau", "return { value = 5 }");

    auto result = check(R"(
        local Storage = engine:Service("Storage")
        local Util = require(Storage.Util)
        local value = Util.value
        local awaited = require(engine:Service("Storage"):Await("Util")).value
        local health = Storage.Hero.Health
        local volume = Storage.Config.volume
        local util = Storage.Util
    )");

    LUAU_LSP_REQUIRE_NO_ERRORS(result);
    CHECK_EQ(Luau::toString(requireType("value")), "number");
    CHECK_EQ(Luau::toString(requireType("awaited")), "number");
    CHECK_EQ(Luau::toString(requireType("health")), "number");
    CHECK_EQ(Luau::toString(requireType("volume")), "number");
    CHECK_EQ(Luau::toString(requireType("util")), "Code");
}

TEST_CASE_FIXTURE(Fixture, "unknown_tree_children_are_reported")
{
    useCustomPlatform(*this);

    auto result = check(R"(
        local missing = engine:Service("Storage").Missing
    )");

    LUAU_LSP_REQUIRE_ERROR_COUNT(1, result);
}

TEST_CASE_FIXTURE(Fixture, "custom_services_are_auto_imported_with_the_custom_getter")
{
    useCustomPlatform(*this);
    client->globalConfig.completion.imports.enabled = true;
    auto [source, marker] = sourceWithMarker(R"(
        |
    )");
    auto uri = newDocument("foo.luau", source);

    lsp::CompletionParams params;
    params.textDocument = lsp::TextDocumentIdentifier{uri};
    params.position = marker;
    auto result = workspace.completion(params, nullptr);

    auto storage = findItem(result, "Storage");
    REQUIRE(storage);
    CHECK_EQ(storage->detail, "Auto-import");
    REQUIRE_EQ(storage->additionalTextEdits.size(), 1);
    CHECK_EQ(storage->additionalTextEdits[0].newText, "local Storage = engine:Service(\"Storage\")\n");
    CHECK(findItem(result, "Lighting"));
    CHECK_FALSE(findItem(result, "ReplicatedStorage"));
}

TEST_CASE_FIXTURE(Fixture, "custom_service_names_complete_inside_the_getter")
{
    useCustomPlatform(*this);
    auto [source, marker] = sourceWithMarker(R"(
        local storage = engine:Service("|")
    )");
    auto uri = newDocument("foo.luau", source);

    lsp::CompletionParams params;
    params.textDocument = lsp::TextDocumentIdentifier{uri};
    params.position = marker;
    auto result = workspace.completion(params, nullptr);

    CHECK(findItem(result, "Storage"));
    CHECK(findItem(result, "Lighting"));
}

TEST_CASE_FIXTURE(Fixture, "invalid_fills_files_report_errors")
{
    CustomPlatform platform;
    CHECK(platform.applyFills("{ \"services\": 5 }").has_value());
    CHECK(platform.applyFills("not json").has_value());
    CHECK_FALSE(platform.applyFills("{ // comments are allowed\n \"serviceGetter\": \"Fetch\" }").has_value());
    CHECK_EQ(platform.names.serviceGetter, "Fetch");
}

TEST_SUITE_END();
