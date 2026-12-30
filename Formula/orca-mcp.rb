class OrcaMcp < Formula
  desc "Open-source MCP server connecting Grok Bot with Orca (stablyai/orca)"
  homepage "https://github.com/apoloss/orca-connector"
  version "0.1.2"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/apoloss/orca-connector/releases/download/v#{version}/orca-mcp-v#{version}-aarch64-apple-darwin.tar.gz"
      sha256 "4ba2a13755e607c37c5260c8c16f5c1a6d980f5cf2da5f7f16a6f5c65bf57e79"
    end

    on_intel do
      url "https://github.com/apoloss/orca-connector/releases/download/v#{version}/orca-mcp-v#{version}-x86_64-apple-darwin.tar.gz"
      sha256 "56055cddf552967cf1de6c01634864d900ac7bb10a63bd7585f7aa09ce927fdf"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/apoloss/orca-connector/releases/download/v#{version}/orca-mcp-v#{version}-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "58996af2b3446928c4033a47593cd31d35381ce4e29c4255ea912ff7f78b05c7"
    end
  end

  def install
    bin.install "orca-mcp"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/orca-mcp --version")
  end
end
