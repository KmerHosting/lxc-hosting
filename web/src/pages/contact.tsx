import { Tile } from "@/components/ui/carbon";
import { SiteFooter, SiteHeader } from "@/components/site/SiteChrome";
import { CarbonPage, PageHero, PageSection, Prose } from "@/components/site/Page";
import { publicSeo } from "@/lib/seo";
import { setHead } from "@/lib/head";
export default function Contact() {
  setHead(publicSeo({
      title: "Contact - YourTinyServer",
      description: "Contact YourTinyServer support, billing and abuse teams by email.",
      path: "/contact",
    }));
  const contacts = [
    ["Support", "Technical questions about your server.", "support@kmerhosting.com"],
    ["Sales & billing", "Invoices, credits and custom plans.", "billing@kmerhosting.com"],
    ["Abuse", "Report a server violating our AUP.", "abuse@kmerhosting.com"],
  ] as const;
  return (
    <>
      <SiteHeader />
      <CarbonPage>
        <PageHero
          title="Contact us"
          lead={
            <>
              YourTinyServer is operated by <strong>KmerHosting LLC</strong>. Send your request
              directly by email using the appropriate address below.
            </>
          }
        />
        <PageSection>
          <div class="kh-card-grid">
            {contacts.map(([title, text, email]) => (
              <Tile class="kh-card">
                <h3>{title}</h3>
                <p>{text}</p>
                <p>
                  <a href={`mailto:${email}`}>{email}</a>
                </p>
              </Tile>
            ))}
          </div>
        </PageSection>
        <PageSection layer narrow>
          <Prose>
            <h2>Company</h2>
            <p>
              KmerHosting LLC
              <br />
              Corporate address and registration details:{" "}
              <a href="https://kmerhosting.com" target="_blank" rel="noopener noreferrer">
                kmerhosting.com
              </a>
              .
            </p>
          </Prose>
        </PageSection>
      </CarbonPage>
      <SiteFooter />
    </>
  );
}
