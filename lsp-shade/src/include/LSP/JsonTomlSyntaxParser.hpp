#pragma once

#include "nlohmann/json.hpp"
#include "toml11/toml.hpp"

#if defined(__MINGW32__)
#include <intrin.h>
#endif

#ifndef _RYML_SINGLE_HEADER_AMALGAMATED_HPP_
#include "ryml.hpp"
#endif

#include <string>

std::string jsonValueToLuau(const nlohmann::json& val);
std::string tomlValueToLuau(const toml::value& val);
std::string yamlValueToLuau(ryml::ConstNodeRef node);