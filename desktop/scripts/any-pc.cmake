# Read by the speech and summary engines' own builds (through CMAKE_PROJECT_INCLUDE), so an installer
# works on other people's computers and not only on one like the computer that built it.
foreach(setting IN ITEMS
    GGML_NATIVE    # do not tune for this computer's processor
    LLAMA_OPENSSL) # the engine never goes online, and must not pick up this computer's OpenSSL
  set(${setting} OFF CACHE BOOL "Chatterleaf: the same build for every PC" FORCE)
endforeach()
# Microsoft's C++ runtime goes inside the programs: a new PC does not have it, and without it nothing starts
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded" CACHE STRING "Chatterleaf: the runtime inside the program" FORCE)
