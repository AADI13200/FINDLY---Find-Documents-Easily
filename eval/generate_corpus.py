#!/usr/bin/env python3
"""Generate FINDLY's search-evaluation corpus.

Creates realistic files of every supported type, including deliberate *hard negatives*
(files that share some words with a query but are not what the user meant), and writes
`corpus/manifest.json` with each file's age in days. The evaluator sets file mtimes from
the manifest before indexing, so date-based queries are reproducible on any day.

Usage:  python3 eval/generate_corpus.py [--out eval/corpus]
Requires: python-docx python-pptx openpyxl reportlab pillow
"""
import argparse, json, os, shutil
from pathlib import Path

from docx import Document
from pptx import Presentation
from pptx.util import Inches
from openpyxl import Workbook
from reportlab.lib.pagesizes import A4
from reportlab.pdfgen import canvas
from PIL import Image, ImageDraw, ImageFont

MANIFEST = {}


def put(path: Path, days_ago: int):
    MANIFEST[str(path.relative_to(OUT)).replace(os.sep, "/")] = days_ago


def docx(rel, days, title, paras):
    p = OUT / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    d = Document()
    d.core_properties.title = title
    d.add_heading(title, 1)
    for t in paras:
        d.add_paragraph(t)
    d.save(p)
    put(p, days)


def pptx(rel, days, slides):
    p = OUT / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    prs = Presentation()
    for title, bullets in slides:
        s = prs.slides.add_slide(prs.slide_layouts[1])
        s.shapes.title.text = title
        body = s.placeholders[1].text_frame
        body.text = bullets[0]
        for b in bullets[1:]:
            body.add_paragraph().text = b
    prs.save(p)
    put(p, days)


def xlsx(rel, days, sheets):
    p = OUT / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    wb = Workbook()
    wb.remove(wb.active)
    for name, rows in sheets.items():
        ws = wb.create_sheet(name)
        for r in rows:
            ws.append(r)
    wb.save(p)
    put(p, days)


def pdf(rel, days, pages):
    p = OUT / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    c = canvas.Canvas(str(p), pagesize=A4)
    for lines in pages:
        y = 800
        for line in lines:
            c.drawString(60, y, line)
            y -= 18
        c.showPage()
    c.save()
    put(p, days)


def text(rel, days, body):
    p = OUT / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(body, encoding="utf-8")
    put(p, days)


def font(size):
    for f in ["/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
              "/usr/share/fonts/truetype/google-fonts/ofl/opensans/OpenSans[wdth,wght].ttf",
              "C:/Windows/Fonts/consola.ttf", "/System/Library/Fonts/Menlo.ttc"]:
        if os.path.exists(f):
            return ImageFont.truetype(f, size)
    return ImageFont.load_default()


def screenshot(rel, days, lines, bg=(30, 30, 30), fg=(230, 230, 230), size=(1100, 420)):
    p = OUT / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    img = Image.new("RGB", size, bg)
    d = ImageDraw.Draw(img)
    f = font(22)
    y = 30
    for line in lines:
        d.text((30, y), line, fill=fg, font=f)
        y += 34
    img.save(p)
    put(p, days)


def photo(rel, days, color, shape="car"):
    """Image with no text: only its name/metadata can match."""
    p = OUT / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    img = Image.new("RGB", (800, 500), (180, 200, 220))
    d = ImageDraw.Draw(img)
    if shape == "car":
        d.rectangle([150, 250, 650, 360], fill=color)
        d.polygon([(250, 250), (330, 170), (500, 170), (580, 250)], fill=color)
        d.ellipse([200, 330, 290, 420], fill=(20, 20, 20))
        d.ellipse([510, 330, 600, 420], fill=(20, 20, 20))
    else:
        d.ellipse([250, 100, 550, 400], fill=color)
    img.save(p, quality=88)
    put(p, days)


def build():
    # ---------------- Cloud / AWS
    pdf("Documents/Work/AWS_Cloud_Architecture.pdf", 40, [
        ["AWS Reference Architecture - Customer Portal", "", "Overview of the infrastructure diagram:",
         "Route 53 -> CloudFront -> Application Load Balancer -> ECS Fargate services.",
         "Static assets are stored in Amazon S3 and cached by CloudFront edge locations.",
         "Data tier: Amazon RDS PostgreSQL (Multi-AZ) and ElastiCache Redis."],
        ["Security", "IAM roles per service, KMS encryption at rest, WAF in front of CloudFront.",
         "VPC with public and private subnets across three availability zones."],
    ])
    docx("Documents/Work/azure_migration_notes.docx", 90, "Azure migration notes",
         ["We evaluated moving the portal to Azure App Service.", "Blob Storage would replace the current object store.",
          "Decision: stay on the existing cloud provider for now."])
    pptx("Documents/Talks/Cloud_Computing_Intro.pptx", 120, [
        ("Introduction to Cloud Computing", ["What is cloud computing?", "On-demand compute, storage and networking"]),
        ("Service models", ["IaaS, PaaS and SaaS", "Shared responsibility model"]),
        ("Benefits", ["Elasticity and pay-as-you-go pricing", "Global reach"]),
    ])
    pptx("Documents/Talks/team_offsite_agenda.pptx", 15, [
        ("Team offsite", ["Day 1: roadmap review", "Day 2: hiking and dinner"]),
        ("Logistics", ["Hotel booking", "Train tickets"]),
    ])

    # ---------------- ML / NLP
    pptx("University/NLP/NLP_Lecture_Transformers.pptx", 200, [
        ("Natural Language Processing", ["Tokenization, embeddings and language models"]),
        ("Neural network diagram", ["Encoder-decoder architecture", "Self-attention layers", "Feed-forward blocks"]),
        ("Applications", ["Machine translation", "Question answering", "Summarization"]),
    ])
    docx("University/ML_Project/project_report.docx", 60, "Machine Learning Project Report",
         ["Goal: predict customer churn using gradient boosted trees and a small neural network.",
          "Dataset: 120,000 rows, 38 features. We used scikit-learn and PyTorch.",
          "Results: XGBoost reached 0.91 AUC; the neural network reached 0.88."])
    text("University/ML_Project/experiments.md", 58,
         "# Experiment log\n\n- lr=0.001, batch 64: val loss 0.31\n- added dropout: val loss 0.29\n- Next: try learning rate schedule for the churn model.\n")
    text("University/ML_Project/train_config.json", 61,
         json.dumps({"model": "churn-classifier", "optimizer": "adam", "learning_rate": 0.001, "epochs": 30,
                     "features": ["tenure", "monthly_charges", "contract_type"]}, indent=2))
    docx("Documents/Personal/book_list.docx", 300, "Books to read",
         ["The Pragmatic Programmer", "Thinking, Fast and Slow", "A novel about machines and learning to love again"])

    # ---------------- Security / crypto
    docx("University/Security/AES_vs_RSA_comparison.docx", 150, "Symmetric vs Asymmetric Encryption",
         ["This document compares AES and RSA.", "AES is a symmetric block cipher with 128, 192 or 256-bit keys; it is fast for bulk data.",
          "RSA is an asymmetric algorithm based on factoring large primes; it is used for key exchange and digital signatures.",
          "In practice TLS uses RSA or ECDHE to agree on an AES session key."])
    pdf("University/Security/cybersecurity_policy.pdf", 25, [
        ["Information Security Policy", "Password requirements: minimum 14 characters, MFA required.",
         "Phishing awareness training every quarter.", "Incident response: report within 24 hours to the security team."],
    ])
    text("Documents/Work/cloud_security_checklist.md", 20,
         "# Cloud security checklist\n\n- Enable MFA on root accounts\n- Encrypt S3 buckets\n- Rotate access keys every 90 days\n- Review security groups for 0.0.0.0/0\n")
    text("Documents/Work/password_manager_comparison.txt", 400,
         "Bitwarden vs 1Password: both encrypt the vault locally. Pricing and family plans differ.")

    # ---------------- Finance
    xlsx("Documents/Finance/Monthly_Expenses_2026.xlsx", 22, {
        "Expenses": [["Date", "Category", "Description", "Amount"],
                     ["2026-10-01", "Rent", "Apartment", 1450], ["2026-10-03", "Groceries", "Supermarket", 86.4],
                     ["2026-10-07", "Transport", "Metro card", 40], ["2026-10-12", "Utilities", "Electricity bill", 63.1]],
        "Summary": [["Category", "Total"], ["Rent", 1450], ["Groceries", 312.2], ["Transport", 80]],
    })
    xlsx("Documents/Work/Q3_sales_pipeline.xlsx", 70, {
        "Pipeline": [["Account", "Stage", "Value"], ["Acme Corp", "Negotiation", 120000], ["Globex", "Proposal", 45000]],
    })
    text("Documents/Finance/budget_2025.csv", 380, "month,income,savings\n2025-01,4200,600\n2025-02,4200,650\n")
    pdf("Downloads/invoice_hosting_october.pdf", 33, [
        ["INVOICE #2026-1043", "Web hosting - October", "Amount due: $49.00", "Thank you for your business."]])

    # ---------------- Career
    docx("Documents/Career/Resume_Internship_2025.docx", 330, "Resume - Priya Sharma",
         ["Objective: Software engineering internship.", "Education: B.Tech Computer Science.",
          "Projects: churn prediction model, campus events app.", "Skills: Python, SQL, React, AWS."])
    docx("Documents/Career/Resume_FullTime_2026.docx", 10, "Resume - Priya Sharma",
         ["Experience: Software Engineer Intern at Acme Corp (summer 2025).", "Skills: Python, TypeScript, Kubernetes."])
    docx("Documents/Career/cover_letter_acme.docx", 335, "Cover letter",
         ["Dear Hiring Manager, I am applying for the summer internship position at Acme Corp."])
    text("Downloads/internship_offer_letter.txt", 320,
         "Congratulations! We are pleased to offer you the Software Engineering Intern position starting June 2025. Please sign and return by May 15.")

    # ---------------- Dev / errors
    screenshot("Pictures/Screenshots/screenshot_python_error.png", 5, [
        "Traceback (most recent call last):",
        '  File "train.py", line 42, in <module>',
        "    import torch",
        "ModuleNotFoundError: No module named 'torch'",
    ])
    screenshot("Pictures/Screenshots/Screenshot_contact_card.png", 45, [
        "Contact", "Name: Daniel Okafor", "Phone: +44 20 7946 0958", "Email: daniel@example.org",
    ], bg=(250, 250, 250), fg=(20, 20, 20))
    screenshot("Pictures/Screenshots/screenshot_build_success.png", 6, [
        "> npm run build", "vite v6 building for production...", "built in 2.41s", "Done.",
    ])
    text("Documents/Dev/python_installation_problem.md", 100,
         "# Python installation problem\n\nOn Windows, `pip install` failed with `SSL: CERTIFICATE_VERIFY_FAILED`.\n"
         "Fix: update certifi and set the corporate proxy CA bundle.\n")
    text("Documents/Dev/nginx.conf.txt", 210, "server { listen 80; server_name example.org; location / { proxy_pass http://app:3000; } }")
    text("Documents/Dev/kubernetes_notes.html", 140,
         "<html><head><title>Kubernetes notes</title></head><body><h1>Pods</h1><p>A pod is the smallest deployable unit.</p>"
         "<script>console.log('should not be indexed: xylophone')</script></body></html>")
    text("Documents/Dev/sitemap.xml", 160,
         '<?xml version="1.0"?><urlset><url><loc>https://example.org/pricing</loc></url><url><loc>https://example.org/blog</loc></url></urlset>')
    text("Documents/Dev/meeting_notes.rtf", 12,
         r"{\rtf1\ansi{\fonttbl{\f0 Calibri;}}\f0 Sprint retro notes\par Deployment pipeline was slow; we will cache Docker layers.\par}")

    # ---------------- Images without text
    photo("Downloads/red_sports_car.jpg", 80, (200, 30, 30))
    photo("Pictures/Holiday/beach_sunset.jpg", 250, (240, 140, 40), shape="sun")
    photo("Pictures/Holiday/IMG_2041.jpg", 251, (60, 120, 200), shape="sun")

    # ---------------- Misc distractors
    text("Documents/Personal/grocery_list.txt", 2, "milk, eggs, spinach, rice, coffee")
    text("Documents/Personal/travel_plan_lisbon.md", 30, "# Lisbon trip\n\nFlights booked. Visit Belem tower and try pasteis de nata.")
    docx("Documents/Personal/car_insurance_renewal.docx", 50, "Car insurance renewal",
         ["Your policy renews on 1 December. Premium: 540 EUR per year."])
    pdf("Documents/Work/employee_handbook.pdf", 500, [
        ["Employee Handbook", "Working hours, leave policy and code of conduct.", "Remote work is allowed up to three days per week."]])
    text("Downloads/readme_old_project.md", 700, "# Old project\n\nLegacy PHP application. Not maintained.")


def main():
    global OUT
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=str(Path(__file__).parent / "corpus"))
    args = ap.parse_args()
    OUT = Path(args.out)
    if OUT.exists():
        shutil.rmtree(OUT)
    OUT.mkdir(parents=True)
    build()
    (OUT / "manifest.json").write_text(json.dumps(MANIFEST, indent=2, sort_keys=True))
    print(f"wrote {len(MANIFEST)} files to {OUT}")


if __name__ == "__main__":
    main()
