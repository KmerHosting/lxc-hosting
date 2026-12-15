import { Tile } from "@/components/ui/carbon";
import { SiteHeader, SiteFooter } from "@/components/site/SiteChrome";
import { CarbonPage, PageHero, PageSection, Prose } from "@/components/site/Page";
import { publicSeo } from "@/lib/seo";
import { setHead } from "@/lib/head";
export default function Privacy() {
  setHead(publicSeo({
      title: "Privacy Policy — YourTinyServer",
      description: "YourTinyServer Privacy Policy, aligned with KmerHosting LLC.",
      path: "/legal/privacy",
    }));
  return (
    <>
      <SiteHeader />
      <CarbonPage>
        <PageHero title={<>Privacy Policy</>} />
        <PageSection narrow>
          <Prose>
            <p class="kh-prose__meta">Last updated: July 2026</p>

            <Tile class="kh-note">
              <p>
                YourTinyServer is operated by <strong>KmerHosting LLC</strong>. This Privacy Policy
                is aligned with, and incorporates by reference, the policy published at{" "}
                <a
                  href="https://kmerhosting.com/legal/privacy"
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  kmerhosting.com/legal/privacy
                </a>
                .
              </p>
            </Tile>

            <h2>Data we collect</h2>
            <ul>
              <li>Account data: name, email, country, hashed password.</li>
              <li>Billing data: credit adjustments, invoices, receipts and support requests.</li>
              <li>Service data: server metadata, resource usage, logs required for operations.</li>
              <li>Technical data: IP address, browser user-agent, security logs.</li>
            </ul>

            <h2>How we use it</h2>
            <p>To provide the Service, bill you, prevent abuse, and comply with law.</p>

            <h2>Sharing</h2>
            <p>
              We share data with service and infrastructure providers and authorities when legally
              required. We never sell personal data.
            </p>

            <h2>Your rights</h2>
            <p>
              You can access, correct or delete your data by contacting{" "}
              <a href="mailto:privacy@kmerhosting.com">privacy@kmerhosting.com</a>.
            </p>

            <h2>Retention</h2>
            <p>
              Account and billing records are retained as required by tax and accounting law.
              Service logs are rotated on a rolling basis.
            </p>
          </Prose>
        </PageSection>
      </CarbonPage>
      <SiteFooter />
    </>
  );
}
