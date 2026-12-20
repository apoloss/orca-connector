class OrcaMcp < Formula
  desc "Open-source MCP server connecting Grok Bot with Orca (stablyai/orca)"
  homepage "https://github.com/apoloss/orca-connector"
  version "0.1.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/apoloss/orca-connector/releases/download/v#{version}/orca-mcp-v#{version}-aarch64-apple-darwin.tar.gz"
      sha256 "99c5c7d378c49ab8d05081a88f0dc3428b54227a39ccb7764fbe24966263cae9"
    end

    on_intel do
      url "https://github.com/apoloss/orca-connector/releases/download/v#{version}/orca-mcp-v#{version}-x86_64-apple-darwin.tar.gz"
      sha256 "2ed537c5cdc002d1f1840c8e5eb90f34233dd655d2db61865ee68c733de0669e"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/apoloss/orca-connector/releases/download/v#{version}/orca-mcp-v#{version}-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "2d4cdb3f710b2e4a1eb257c63b25e12fb555e6ee855b8dd801925b05091df140"
    end
  end

  def install
    bin.install "orca-mcp"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/orca-mcp --version")
  end
end
