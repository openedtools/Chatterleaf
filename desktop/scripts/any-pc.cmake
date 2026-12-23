# Read by the speech and summary engines' own builds (through CMAKE_PROJECT_INCLUDE), so an installer
# works on other people's computers and not only on one like the computer that built it.
foreach(setting IN ITEMS
    GGML_NATIVE    # do not tune for this computer's processor
    LLAMA_OPENSSL) # the engine never goes online, and must not pick up this computer's OpenSSL
  set(${setting} OFF CACHE BOOL "Chatterleaf: the same build for every PC" FORCE)
endforeach()
